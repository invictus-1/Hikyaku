# Security

Please report anything that could harm somebody's files or PC privately through **Security > Report a vulnerability** on the repository's page, not in a public issue.

## What protects you

- **No administrator, no service, nothing at startup.** Hikyaku runs with your own rights, only while its window is open. The setup refuses to run as administrator.
- **Nothing is overwritten or deleted by accident.** Copies are written under a temporary name and get their real one only when they are proven. If another program has taken that name meanwhile, Windows refuses, and nothing is lost.
- **Links aren't followed.** Symbolic links, junctions and other special entries are named in the report and left alone, so a transfer can't end up somewhere else.
- **Records are checked, not trusted.** Resume and Recheck compare the files themselves with what was saved.
- **The window can't reach the internet.** Its page is built in, may not open other pages and has no access to the network. Names of files are shown as text, never as part of the page.
- **One question to GitHub a day** at most, for the newest version number over HTTPS. You can switch it off. Hikyaku never downloads or starts an update.
- **Only Windows' own libraries are loaded**, and only from Windows' folder. A file that lies beside Hikyaku in your downloads is never run.
- **Explorer stays as it is until you say so.** Only if you switch on "Hikyaku in Explorer", one small file is written beside Hikyaku.exe, and Windows is told about it for your account alone. It only looks at files you paste or right-click, never at the keyboard, asks, and starts Hikyaku. It changes no files itself. Whenever something is unclear, Windows copies as always. Switching it off, or removing Hikyaku, takes the file and all its entries away. Its source is in `explorer/`.
- **Installing copies one file**, reads it back and starts it once to see that it works. Nothing is fetched.

## What doesn't

- A checksum list proves that files match the list. It doesn't prove who made the list.
- Programs that already run with your rights can change your files, also right after they were checked.
- Permissions and compression of the originals aren't carried over. The copy gets those of its new folder. Files that Windows encrypted for your account (EFS) aren't copied, because the copy would be readable for others.
- The records of transfers hold the names of your files. They stay on your PC in `%LOCALAPPDATA%\Hikyaku\Jobs`. Remove them one by one under Recovery, or all at once when you remove Hikyaku.
