// Runs Node behind the engine shell's interface (docs/shell.md), as a real engine for the harness
// to grade. Modules are unsupported.
import fs from 'node:fs';
import vm from 'node:vm';

const stop = (code, line) => {
  fs.writeSync(2, `vsh: ${line}\n`);
  process.exit(code);
};

const host = context => {
  const global = vm.runInContext('globalThis', context);
  const evaluate = source => vm.runInContext(source, context);
  global.print = text => { fs.writeSync(1, `${text}\n`); };
  global.$262 = {
    global,
    gc: () => {},
    evalScript: evaluate,
    createRealm: () => host(vm.createContext({})),
    detachArrayBuffer: buffer => { structuredClone(buffer, { transfer: [buffer] }); },
  };
  return global.$262;
};

const context = vm.createContext({});
host(context);
process.on('unhandledRejection', () => {});

for (const argument of process.argv.slice(2)) {
  const [kind, path] = argument.split(/=(.*)/s);
  if (kind === '--no-can-block') continue;
  if (kind === '--module') stop(3, 'unsupported modules');
  const source = fs.readFileSync(path, 'utf8');
  let script;
  try {
    script = new vm.Script(kind === '--strict' ? `"use strict"; ${source}` : source);
  } catch (error) {
    stop(1, `uncaught parse ${error.name}: ${error.message}`);
  }
  try {
    script.runInContext(context);
  } catch (error) {
    stop(1, `uncaught runtime ${error?.constructor?.name}: ${String(error?.message).split('\n')[0]}`);
  }
  await new Promise(resolve => setImmediate(resolve));
}
