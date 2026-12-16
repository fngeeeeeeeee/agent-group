//! One provider session per orchestrator call. The orchestrator alone releases a reply.
pub(crate) mod agy;
pub(crate) mod bridge;
pub(crate) mod claude;
pub(crate) mod codex;
pub(crate) mod dsh;

use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::config::AgentKind;
use crate::process::CommandSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Running,
    TakenOver,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub agent: AgentKind,
    pub session_id: String,
    pub turn_id: String,
    pub call: u32,
    pub phase: Phase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Terminal {
    pub command: CommandSpec,
    pub secret: Option<(&'static str, String)>,
}

pub(crate) enum Client {
    Harness,
    Terminal(Terminal),
    Console(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ClaudeResume {
    pub session_id: String,
    pub bridge_id: String,
}

struct Active {
    view: View,
    client: Client,
    taken: bool,
    completed: bool,
    handback: bool,
    reply: Option<String>,
    claude_resume: Option<ClaudeResume>,
}

#[derive(Default)]
pub(crate) struct Control(Mutex<Option<Active>>);

impl Control {
    pub fn start(&self, view: View, client: Client) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| anyhow!("原生会话状态不可用"))?;
        let taken = view.phase == Phase::TakenOver;
        *state = Some(Active {
            view,
            client,
            taken,
            completed: false,
            handback: false,
            reply: None,
            claude_resume: None,
        });
        Ok(())
    }

    pub fn open(&self, session_id: &str, takeover: bool) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| anyhow!("原生会话状态不可用"))?;
        let active = state
            .as_mut()
            .filter(|active| active.view.session_id == session_id)
            .ok_or_else(|| anyhow!("这次原生会话已经结束或切换"))?;
        if active.handback {
            bail!("这次会话正在交还群聊");
        }
        if takeover && active.taken {
            return Ok(());
        }
        if active.completed && !active.taken {
            bail!("这次调用已经完成");
        }
        // Spawn under the same lock used to release a reply. A fast completion
        // cannot route onward between opening the terminal and setting takeover.
        match &active.client {
            Client::Harness => {
                if !takeover { bail!("请在 DeepSeek Harness 侧栏打开对应的 Agent Group 会话"); }
            }
            Client::Terminal(terminal) => {
                crate::process::open_terminal(&terminal.command, terminal.secret.as_ref())?
            }
            Client::Console(pid) => crate::process::open_console(*pid)?,
        }
        if takeover {
            active.taken = true;
            active.view.phase = if active.completed {
                Phase::Ready
            } else {
                Phase::TakenOver
            };
        }
        Ok(())
    }

    pub fn handback(&self, session_id: &str, turn_id: &str) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| anyhow!("原生会话状态不可用"))?;
        let active = state
            .as_mut()
            .filter(|a| a.view.session_id == session_id && a.view.turn_id == turn_id && a.taken)
            .ok_or_else(|| anyhow!("原生会话或回合已经切换"))?;
        if !active.completed {
            bail!("等原生客户端当前回合完成后再交还");
        }
        active.handback = true;
        Ok(())
    }

    pub fn active_turn(&self, turn_id: &str) {
        if let Ok(mut state) = self.0.lock()
            && let Some(active) = state.as_mut()
            && active.view.turn_id != turn_id
        {
            active.view.turn_id = turn_id.into();
            active.completed = false;
            active.handback = false;
            active.reply = None;
            active.view.phase = if active.taken {
                Phase::TakenOver
            } else {
                Phase::Running
            };
        }
    }

    pub fn harness_status(&self, label: String, running: bool) -> bool {
        let Ok(mut state) = self.0.lock() else { return false };
        let Some(active) = state.as_mut() else { return false };
        active.view.label = Some(label);
        if running {
            active.completed = false;
            active.reply = None;
            active.handback = false;
            active.view.phase = if active.taken { Phase::TakenOver } else { Phase::Running };
        }
        active.handback
    }

    pub fn completed(&self, reply: &str) {
        if let Ok(mut state) = self.0.lock()
            && let Some(active) = state.as_mut()
        {
            active.completed = true;
            active.reply = Some(reply.into());
            if active.taken {
                active.view.phase = Phase::Ready;
            }
        }
    }

    pub fn pending_reply(&self) -> Option<String> {
        let state = self.0.lock().ok()?;
        let active = state.as_ref()?;
        if active.taken {
            active.reply.clone()
        } else {
            None
        }
    }

    pub fn remember_claude(&self, resume: ClaudeResume) {
        if let Ok(mut state) = self.0.lock()
            && let Some(active) = state.as_mut()
        {
            active.claude_resume = Some(resume);
        }
    }

    pub fn claude_resume(&self) -> Option<ClaudeResume> {
        self.0.lock().ok()?.as_ref()?.claude_resume.clone()
    }

    pub fn take_reply(&self) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        if state
            .as_ref()
            .is_some_and(|a| a.completed && (!a.taken || a.handback))
        {
            *state = None;
            true
        } else {
            false
        }
    }

    pub fn view(&self) -> Option<View> {
        self.0
            .lock()
            .ok()?
            .as_ref()
            .map(|active| active.view.clone())
    }

    pub fn clear(&self) {
        if let Ok(mut state) = self.0.lock() {
            *state = None;
        }
    }
}

pub(crate) struct Reply {
    pub text: String,
    pub duration: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_native_turn_invalidates_an_old_handback() {
        let control = Control::default();
        control
            .start(
                View {
                    agent: AgentKind::Codex,
                    session_id: "thread".into(),
                    turn_id: "first".into(),
                    call: 1,
                    phase: Phase::Running,
                    label: None,
                },
                Client::Console(0),
            )
            .unwrap();
        control.0.lock().unwrap().as_mut().unwrap().taken = true;
        control.completed("first reply");
        assert!(!control.take_reply());
        assert!(control.handback("thread", "first").is_ok());
        control.active_turn("second");
        assert!(control.handback("thread", "first").is_err());
        assert!(!control.take_reply());
        control.completed("second reply");
        assert_eq!(control.pending_reply().as_deref(), Some("second reply"));
        assert!(control.handback("thread", "second").is_ok());
        assert!(control.take_reply());
        assert!(!control.take_reply());
    }
}
