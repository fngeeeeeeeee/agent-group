import { useCallback } from "react";
import { addInstance, workspaceLocked } from "../types";
import type { AgentKind, MemberConfig } from "../types";
import type { GroupState } from "./useGroupState";

export function useMembers({patch}: GroupState) {
  const changeMembers = useCallback((gid:string, change:(list:MemberConfig[])=>MemberConfig[], pathOnly=false) => {
    patch(gid,g=>{
      if (workspaceLocked(g) && !pathOnly) return {};
      return { members:change(g.members),updatedAt:Date.now() };
    });
  },[patch]);
  const invite = (gid:string,kind:AgentKind,path?:string|null) =>
    changeMembers(gid,list=>addInstance(list,kind,path));
  const removeMember = (gid:string,id:string) => changeMembers(gid,list=>{
    const rest=list.filter(m=>m.instance_id!==id);
    if (rest.length && !rest.some(m=>m.is_leader)) rest[0]={...rest[0],is_leader:true};
    return rest;
  });
  const makeLeader = (gid:string,id:string) =>
    changeMembers(gid,list=>list.map(m=>({...m,is_leader:m.instance_id===id})));
  const renameMember = (gid:string,id:string,name:string) =>
    changeMembers(gid,list=>list.map(m=>m.instance_id===id ? {...m,name} : m));
  const setCliPath = (gid:string,id:string,path:string|null) =>
    changeMembers(gid,list=>list.map(m=>m.instance_id===id ? {...m,cli_path:path} : m),true);

  return { invite, removeMember, makeLeader, renameMember, setCliPath,
    setRole: (gid: string, id: string, duty: string, instructions: string) =>
      changeMembers(gid, list => list.map(m => m.instance_id === id ? {...m, duty, instructions} : m)),
  };
}
