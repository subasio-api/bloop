// A command running in a terminal of its own that can be sent a real Ctrl+C, for check-dev.mjs.
// (On Windows, `child.kill('SIGINT')` just ends the process: no Ctrl+C is ever delivered.)
import { execFileSync, spawn } from 'node:child_process';
import { openSync } from 'node:fs';
import { killTree } from './procs.mjs';

// One compiled method does the whole key press: PowerShell stops running further lines of its own once
// it has left its console. It only ever sends to the new terminal: failing to join it sends nothing.
const KERNEL = [
  '[DllImport("kernel32.dll")] static extern bool FreeConsole();',
  '[DllImport("kernel32.dll")] static extern bool AttachConsole(uint pid);',
  '[DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(System.IntPtr h, bool add);',
  '[DllImport("kernel32.dll")] static extern bool GenerateConsoleCtrlEvent(uint e, uint group);',
  'public static int CtrlC(uint pid) {',
  '  FreeConsole();',
  '  if (!AttachConsole(pid)) return 2;',
  '  SetConsoleCtrlHandler(System.IntPtr.Zero, true);',
  '  if (!GenerateConsoleCtrlEvent(0, 0)) return 3;',
  '  System.Threading.Thread.Sleep(500);',
  '  return 0;',
  '}',
].join(' ');

/** Runs PowerShell lines, with the Windows console calls available as [Bloop.Console]. */
const powershell = (...lines) =>
  execFileSync('powershell', ['-NoProfile', '-Command', '-'], {
    encoding: 'utf8',
    input: [
      `Add-Type -Namespace Bloop -Name Console -MemberDefinition '${KERNEL}'`,
      ...lines,
      '',
    ].join('\n'),
  });

const quoted = (s) => `'${s.replace(/'/g, "''")}'`;

function windowsTerminal(command, cwd, log) {
  const out = powershell(
    // Some parents switch Ctrl+C off for everything they start; a person's terminal has it on.
    '[Bloop.Console]::SetConsoleCtrlHandler([IntPtr]::Zero, $false) | Out-Null',
    `(Start-Process cmd.exe -ArgumentList ${quoted(`/c ${command} > "${log}" 2>&1`)} -WorkingDirectory ${quoted(cwd)} -WindowStyle Hidden -PassThru).Id`,
  );
  const pid = Number(out.trim());
  return {
    ctrlC: () => powershell(`exit [Bloop.Console]::CtrlC(${pid})`),
    close: () => killTree(pid),
  };
}

function unixTerminal(command, cwd, log) {
  const out = openSync(log, 'w');
  const child = spawn(command, { shell: true, cwd, detached: true, stdio: ['ignore', out, out] });
  return {
    // What Ctrl+C does: the signal goes to the whole foreground process group.
    ctrlC: () => process.kill(-child.pid, 'SIGINT'),
    close: () => killTree(child.pid),
  };
}

export const openTerminal = process.platform === 'win32' ? windowsTerminal : unixTerminal;
