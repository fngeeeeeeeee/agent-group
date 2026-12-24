use super::*;

impl Sessions {
    pub(super) fn begin(&self, group_id: &str) -> Result<Handle, String> {
        let mut map = self
            .inner
            .lock()
            .map_err(|_| "会话表锁定失败".to_string())?;
        if map.contains_key(group_id) {
            return Err("这个群还有一次会话在跑，先等它结束或点终止".into());
        }
        let h = Handle {
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            native: Arc::default(),
            parallel_retry: Arc::default(),
        };
        map.insert(group_id.to_string(), h.clone());
        Ok(h)
    }

    pub(super) fn end(&self, group_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(group_id);
        }
    }

    pub fn pause(&self, group_id: &str) -> Result<(), String> {
        self.set_paused(group_id, true)
    }

    pub fn resume(&self, group_id: &str) -> Result<(), String> {
        self.set_paused(group_id, false)
    }

    pub fn stop(&self, group_id: &str) {
        if let Ok(map) = self.inner.lock() {
            if let Some(h) = map.get(group_id) {
                h.cancel.store(true, Ordering::Relaxed);
                if let Ok(tasks) = h.parallel_retry.lock() {
                    tasks.cancel_all();
                }
            }
        }
    }

    pub fn stop_task(&self, group_id: &str, task_id: &str) -> Result<(), String> {
        let handle = self
            .inner
            .lock()
            .map_err(|_| "会话表不可用")?
            .get(group_id)
            .cloned()
            .ok_or("该群没有运行中任务")?;
        handle
            .parallel_retry
            .lock()
            .map_err(|_| "任务状态不可用")?
            .cancel_one(task_id)
    }

    pub fn retry_parallel(&self, group_id: &str, task_id: &str) -> Result<(), String> {
        let handle = self
            .inner
            .lock()
            .map_err(|_| "会话表锁定失败")?
            .get(group_id)
            .cloned()
            .ok_or("这个群没有正在运行的并行任务")?;
        let mut retry = handle
            .parallel_retry
            .lock()
            .map_err(|_| "并行任务状态不可用")?;
        retry.choose(task_id)
    }

    fn native_control(&self, group_id: &str) -> Result<Arc<native::Control>, String> {
        let map = self
            .inner
            .lock()
            .map_err(|_| "会话表锁定失败".to_string())?;
        map.get(group_id)
            .map(|h| h.native.clone())
            .ok_or_else(|| "这个群的原生会话未在运行".into())
    }

    pub fn open_native(
        &self,
        group_id: &str,
        session_id: &str,
        takeover: bool,
    ) -> Result<(), String> {
        self.native_control(group_id)?
            .open(session_id, takeover)
            .map_err(|error| format!("{error:#}"))
    }

    pub fn handback_native(
        &self,
        group_id: &str,
        session_id: &str,
        turn_id: &str,
    ) -> Result<(), String> {
        self.native_control(group_id)?
            .handback(session_id, turn_id)
            .map_err(|error| format!("{error:#}"))
    }

    fn set_paused(&self, group_id: &str, value: bool) -> Result<(), String> {
        let map = self
            .inner
            .lock()
            .map_err(|_| "会话表锁定失败".to_string())?;
        if let Some(h) = map.get(group_id) {
            h.paused.store(value, Ordering::Relaxed);
        }
        Ok(())
    }
}
