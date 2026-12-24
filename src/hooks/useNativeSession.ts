import * as api from "../api";
import { chatOptions } from "./groupModel";
import type { GroupState } from "./useGroupState";
import type { Messages } from "./useMessages";
import type { Settings } from "./usePersistence";

export function useNativeSession(
  {groupsRef, patch}: GroupState, {say}: Messages, {limits, bypass, nativeClients}: Settings,
) {
  function controlNative(gid: string, action: "view" | "takeover" | "handback") {
    const group = groupsRef.current.find((group) => group.id === gid);
    const session = group?.native;
    if (!session) return;
    if (group.nativeArchived) {
      if (action !== "handback") return;
      void api.recoverNativeChat(chatOptions(group, limits, bypass, nativeClients), session.session_id, session.turn_id)
        .then(() => patch(gid, (current) => current.nativeArchived ? { native: null, nativeArchived: false } : {}))
        .catch((error) => say(gid, String(error), true));
      return;
    }
    const operation = action === "handback"
      ? api.handbackNativeChat(gid, session.session_id, session.turn_id)
      : api.openNativeChat(gid, session.session_id, action === "takeover");
    void operation.catch((error) => say(gid, String(error), true));
  }
  return controlNative;
}
