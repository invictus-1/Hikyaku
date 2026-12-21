# Read only the hidden Hikyaku test window. Never search or control the desktop.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$handle = [IntPtr]::new([long]$env:HIKYAKU_TEST_WINDOW)
if ($handle -eq [IntPtr]::Zero) { throw 'Missing test window' }
$root = [Windows.Automation.AutomationElement]::FromHandle($handle)
if ($root.Current.ProcessId -ne [int]$env:HIKYAKU_TEST_PID) { throw 'Unexpected test window' }
$expected = $env:HIKYAKU_TEST_LABELS.Split('|')
$timer = [Diagnostics.Stopwatch]::StartNew()
do {
    $nodes = $root.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)
    $names = foreach ($node in $nodes) {
        $item = $node.Current
        if ($item.ControlType -eq [Windows.Automation.ControlType]::ProgressBar -and $item.Name -eq 'Transfer progress') {
            $range = $node.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).Current
            if ($range.Minimum -eq 0 -and $range.Maximum -eq 100 -and $range.Value -eq 0) { $item.Name }
        } elseif ($item.ControlType -eq [Windows.Automation.ControlType]::Edit -and $item.Name -eq 'Search loaded transfers') {
            $item.Name
        } elseif ($item.ControlType -eq [Windows.Automation.ControlType]::ComboBox -and $item.Name -eq 'Filter transfers') {
            $item.Name
        } elseif ($item.ControlType -eq [Windows.Automation.ControlType]::Button) {
            if ($item.Name -match '^(Inspect|Resume|Recheck) ') {
                $verb = $Matches[1]
                $file = if ($verb -eq 'Recheck') { 'last.txt' } else { 'first.txt' }
                if ($item.Name.Contains($file) -and $item.Name.Contains(('long-path\' * 32)) -and $item.Name.Contains('BLAKE3') -and $item.Name.Contains('D:\fixture')) {
                    $verb
                }
                continue
            }
            $item.Name
        }
    }
    if (@($expected | Where-Object { $_ -cnotin $names }).Count -eq 0) {
        Write-Output "UI Automation found $($expected.Count) expected controls."
        exit 0
    }
    Start-Sleep -Milliseconds 200
} while ($timer.Elapsed.TotalSeconds -lt 6)
throw "Unexpected test controls ($($nodes.Count) elements). Found $($names -join ', ')"
