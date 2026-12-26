import { invoke } from "@tauri-apps/api/core";
import type { Op } from "./ops";

export const cmd = <T>(op: Op, value = "", paths: string[] = []): Promise<T> =>
  invoke("command", { op, value, paths });
