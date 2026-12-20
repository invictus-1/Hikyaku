# Explorer integration on demand

**Decision for the preview** · Keep the existing, opt-in Ctrl+V chooser and its Use Explorer action. For the first installable extension, offer explicit Hikyaku commands on the Windows 11 menu. Treat right-button drags as a separate, optional integration. Neither extension is installed by this build.

| Action | Current behavior | On-demand design |
| --- | --- | --- |
| Ctrl+C or Ctrl+X, then Ctrl+V in a supported folder | Chooser or automatic verified transfer while Hikyaku is open and eligible | Keep this opt-in listener. Menu registration alone cannot redirect Ctrl+V. |
| Right-click a file or folder selection | Explorer menu | Add **Copy with Hikyaku…** and **Move with Hikyaku…**. Launch the app with the selection and ask for a destination. |
| Right-click empty folder space | Native Paste remains available | Add **Paste with Hikyaku** only for a valid filesystem destination and file clipboard. Confirm ambiguous copy or cut intent. |
| Right-drag into a folder, then release | Explorer's drop menu | Add explicit copy and move choices using the drop target folder and drag data. Leave the existing Windows choices intact. |
| Left-drag between Explorer windows, native Paste, transfers started by other apps | Handled by the original application | These operations remain outside the proposed handlers. |
| Drop files directly on Hikyaku | Add the selection for review | Keep this behavior. |
| Virtual folders, offline sources, links or unsupported clipboard formats | Use Explorer | Hide the commands or decline before a transfer starts. |

## Windows interfaces

Microsoft documents [IExplorerCommand with package identity](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/integrate-packaged-app-with-file-explorer) for the Windows 11 context menu. A small native COM component can expose commands for files (`*`), selected folders (`Directory`) and folder backgrounds (`Directory\Background`). A sparse package could give the existing desktop app an identity without bundling the EXE. Opening a menu must never start a transfer. Read the selection on Invoke, launch the transfer process on demand and keep scanning, hashing and UI outside Explorer.

The [right-drag shortcut menu](https://learn.microsoft.com/en-us/windows/win32/shell/context-menu-handlers#creating-drag-and-drop-handlers) uses a separate `IContextMenu` handler under `Directory\shellex\DragDropHandlers`. Validate the target folder and the drag data directly. Never substitute an unrelated clipboard selection. Microsoft's [Shell handler guide](https://learn.microsoft.com/en-us/windows/win32/shell/handlers) distinguishes this from a drop target for a file type. Its copy hook is limited to approving or vetoing certain operations on folders and printers. It does not supply a universal file transfer replacement.

## Handoff and fallback

1. Keep registration optional. Leave native verbs, default drop actions and startup settings unchanged. No service is needed to launch an explicit command.
2. Pass the exact selection, action and destination to Hikyaku in a bounded request scoped to the signed-in user. Validate paths and actions again in Rust. Never interpret a filename as a command. Decline a stale request before any writes.
3. Preserve [Use Explorer](../src/shell.rs) for the clipboard chooser. It revalidates the clipboard and destination, then asks [the chosen folder](../native/windows.cpp) to invoke Paste. For a right-drag, leave the native menu choices available and return control on cancellation. A drag need not have clipboard data.
4. Never retry an accepted job in Explorer automatically. A partial transfer may have already published files. Show the report and Recovery instead.

Before packaging, test command visibility in both menus, multi-selection, tab changes, Unicode paths, unavailable drives, missing app binaries, cancellation and uninstall. For each accepted request, verify that only one engine wrote files. Check that all native commands still work with Hikyaku closed and after removing the extension.
