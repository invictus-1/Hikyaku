// What the part in Explorer and Hikyaku itself both have to know. Each of them includes it.

/// The two parts, as they stand in the registry.
pub const DROP_ID: &str = "{3F0C7A11-5D2E-4C8B-9A36-71E40BD528C1}";
pub const MENU_ID: &str = "{3F0C7A12-5D2E-4C8B-9A36-71E40BD528C1}";
/// The key Hikyaku writes when the person switches this on. Without it nothing happens.
pub const KEY: &str = r"Software\Hikyaku\Explorer";
/// What is said in Explorer. Hikyaku writes the person's language there, under these names.
pub const TEXTS: [(&str, &str); 13] = [
    ("AskCopy", key("Copy with Windows or Hikyaku?")),
    ("AskMove", key("Move with Windows or Hikyaku?")),
    ("Route", key("{name} → {folder}")),
    ("RouteMore", key("{name} and {n} more → {folder}")),
    ("ByHikyaku", key("Hikyaku\nReads every copy back from the drive and compares it.")),
    ("ByWindows", key("Windows\nAs always, without a check.")),
    ("Always", key("Always do it this way")),
    ("Later", key("You can change this in Hikyaku’s settings.")),
    ("Cancel", key("Cancel")),
    ("Paste", key("Paste with Hikyaku")),
    ("Copy", key("Copy with Hikyaku to…")),
    ("Move", key("Move with Hikyaku to…")),
    ("Failed", key("Hikyaku didn’t start. Nothing was copied or moved.")),
];
