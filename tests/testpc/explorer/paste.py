"""Pastes with real keys in a real Explorer of a throwaway Windows, with "always Hikyaku" on: cut and copied files, ordinary folders and
Windows' own ones. The user account control has to be on for it, as on an ordinary PC, and that takes a restart in there.
   python tests/testpc/explorer/paste.py <Hikyaku-Windows.exe> <folder for what it writes>"""
import pathlib, sys, time
S = pathlib.Path(__file__).parent; root = S.parents[2]
sys.path.insert(0, str(root.parent/'Security/fast')); sys.stdout.reconfigure(encoding='utf-8', errors='replace')
from box import Box, Desk, wsb
files = {f'mine/{pathlib.Path(f).name}': f for f in [S/'help.ps1', root/'lang/ja.json', sys.argv[1]]}
PRE = r"""
. C:\mine\help.ps1
md C:\t -Force | Out-Null; Drive_ Y
Set-ItemProperty HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System EnableLUA 1
"select vdisk file=C:\t\Y.vhdx`nattach vdisk" | Out-File C:\t\again.txt -Encoding ascii
Set-Content C:\t\boot0.txt (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.Ticks
shutdown /r /t 3
"""
RESTARTED = r'powershell -NoProfile -c "if ((Get-CimInstance Win32_OperatingSystem).LastBootUpTime.Ticks -eq (Get-Content C:\t\boot0.txt)) { exit 7 } else { exit 0 }"'
with Box(str(pathlib.Path(sys.argv[2])/'explorer'), patience=1500) as b:
    print(b.run(PRE, 120, files)); t0 = time.time(); time.sleep(15); back = again = False
    while not back and time.time() - t0 < 200:
        try: c = wsb('exec', '--id', b.id, '-r', 'System', '-c', RESTARTED, seconds=30)[0]
        except Exception: c = -1
        if c == 0:
            if not again: b.desk.end(); b.desk = Desk(['wsb', 'connect', '--id', b.id]); again = True; time.sleep(12)
            back = wsb('exec', '--id', b.id, '-r', 'ExistingLogin', '-c', 'cmd /c exit 0')[0] == 0
        if not back: time.sleep(5)
    if not back: sys.exit('BAD  no way back in after the restart')
    wsb('exec', '--id', b.id, '-r', 'System', '-c', r'diskpart /s C:\t\again.txt'); time.sleep(8)
    said = b.run((S/'paste.ps1').read_text('utf-8'), 420, files); print(said)
if not said.rstrip().endswith('\n0 bad'): sys.exit('something went wrong in Explorer, see above')
