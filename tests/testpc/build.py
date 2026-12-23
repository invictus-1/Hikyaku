"""Builds what the tests in the throwaway Windows need, into the test program's own folder (never dist or target/release-build):
Hikyaku itself, and in hard/ the engine's own tests and the two programs that interrupt transfers (examples/).
   python tests/testpc/build.py <folder for all of cargo's files>"""
import json, os, pathlib, shutil, subprocess, sys
root = pathlib.Path(__file__).resolve().parents[2]; to = pathlib.Path(sys.argv[1]).resolve()
sys.path.insert(0, str(root.parent/'Security/fast'))
from test import LIBS, QUICK                                          # the same quick settings as every other test build
env = {**os.environ, **QUICK, 'CARGO_TARGET_DIR': str(to)}
def cargo(*a, more=()): return subprocess.run(['cargo', *a, '--release', *LIBS, '--locked', *more], cwd=root, env=env, check=True, stdout=subprocess.PIPE, encoding='utf-8', timeout=1200).stdout
cargo('build', '--bins', '--examples')
made = [json.loads(l) for l in cargo('test', '--lib', '--no-run', more=['--message-format=json']).splitlines() if l.startswith('{')]
own = [m['executable'] for m in made if m.get('executable') and m['profile']['test']]
if len(own) != 1: sys.exit(f'one test program was expected, not {own}')
hard = to/'release/hard'; hard.mkdir(exist_ok=True)
for f, name in (own[0], 'lib.exe'), (to/'release/examples/torture.exe', 'torture.exe'), (to/'release/examples/trial.exe', 'trial.exe'): shutil.copy2(f, hard/name)
print('built:', ', '.join(sorted(f.name for f in hard.iterdir())))
