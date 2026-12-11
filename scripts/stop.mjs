// `npm run stop`: ends dev servers left over from this project and frees their ports.
// `npm run stop -- --list` only shows what it would end.
import { isBusy } from './ports.mjs';
import { devProcesses, killTree, listProcesses, testBrowsers } from './procs.mjs';

const list = listProcesses();
const found = devProcesses(list);
const browsers = testBrowsers(list);
for (const p of found) console.log(`  ${p.pid}  ${p.command.slice(0, 160)}`);
if (browsers.length) console.log(`  and ${browsers.length} test browser processes on bloop-* profiles`);

if (process.argv.includes('--list')) console.log(`${found.length} bloop dev processes running.`);
else {
  for (const p of found) killTree(p.pid);
  for (const p of browsers) killTree(p.pid);
  console.log(
    found.length || browsers.length
      ? `Stopped ${found.length} bloop dev processes and ${browsers.length} test browser processes.`
      : 'Nothing of bloop’s was running.',
  );
  // A port can stay taken for a moment after its owner has gone.
  await new Promise((r) => setTimeout(r, 500));
  for (const port of [8787, 5173, 7447, 7448, 7449])
    if (await isBusy(port))
      console.log(`Port ${port} is still in use, by something that isn’t bloop. Left alone.`);
}
