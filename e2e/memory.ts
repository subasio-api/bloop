// How much memory a browser's processes hold.
import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { promisify } from 'node:util';

const run = promisify(execFile);
const MB = 1024 * 1024;

/** Private memory of each process id, in MB. */
export async function privateMb(ids: number[]): Promise<Map<number, number>> {
  const out = new Map<number, number>();
  if (process.platform !== 'win32') {
    for (const id of ids) {
      try {
        const kb = /RssAnon:\s+(\d+)/.exec(readFileSync(`/proc/${id}/status`, 'utf8'))?.[1];
        if (kb) out.set(id, Number(kb) / 1024);
      } catch {
        /* it has exited */
      }
    }
    return out;
  }
  const script = `Get-Process -Id ${ids.join(',')} -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Id) $($_.PrivateMemorySize64)" }; exit 0`;
  const { stdout } = await run('powershell', ['-NoProfile', '-Command', script]);
  for (const line of stdout.trim().split(/\r?\n/)) {
    const [id, bytes] = line.split(' ').map(Number);
    if (id) out.set(id, bytes / MB);
  }
  return out;
}
