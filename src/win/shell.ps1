# Isle Terminal: the prompt and the greeting. Written by Isle on every start.
$global:__isle = @{ start = $null; mark = [string][char]0xE7F0; rows = [int]$env:ISLE_ROWS }
function global:prompt {
    $ok = $?; $code = $global:LASTEXITCODE; $e = [char]27
    if ($global:__isle.small) { return "$e[J$e[1;97m$([char]0x276F)$e[0m " }
    $h = Get-History -Count 1
    $took = ''
    if ($h -and $h.Id -ne $global:__isle.last) {
        $global:__isle.last = $h.Id
        $s = ($h.EndExecutionTime - $h.StartExecutionTime).TotalSeconds
        if ($s -ge 60) { $took = '{0}m{1}s' -f [int][math]::Floor($s / 60), [int]($s % 60) } elseif ($s -ge 2) { $took = "$([int]$s)s" }
    }
    $p = $PWD.ProviderPath
    if ($p.StartsWith($HOME, [StringComparison]::OrdinalIgnoreCase)) { $p = '~' + $p.Substring($HOME.Length) }
    $parts = $p.Split('\')
    if ($parts.Count -gt 3) { $p = [char]0x2026 + '\' + ($parts[-3..-1] -join '\') }
    $git = ''
    $d = $PWD.ProviderPath
    while ($d) {
        $head = Join-Path $d '.git\HEAD'
        if ([IO.File]::Exists($head)) {
            $r = [IO.File]::ReadAllText($head).Trim()
            $git = if ($r.StartsWith('ref: refs/heads/')) { $r.Substring(16) } else { $r.Substring(0, [math]::Min(7, $r.Length)) }
            break
        }
        $d = [IO.Path]::GetDirectoryName($d)
    }
    $c = if ($ok) { '1;97' } else { '1;31' }
    $global:LASTEXITCODE = $code
    "`n$e[1;97m$p$e[0m $(if ($git) { "$e[38;5;246m$git$e[0m " })$e[38;5;246m$took$e[0m`n$e[${c}m$([char]0x276F)$e[0m "
}
function global:Show-IsleGreeting { if ($global:__isle.rows -gt 0) { [Console]::Write($global:__isle.mark + ("`n" * $global:__isle.rows)) } }
function global:Clear-Screen { Clear-Host; Show-IsleGreeting }
foreach ($n in 'clear', 'cls', 'celar', 'claer') { Set-Alias -Name $n -Value Clear-Screen -Scope Global -Force -Option AllScope }
[Console]::OutputEncoding = [Text.UTF8Encoding]::new()
$global:OutputEncoding = [Text.UTF8Encoding]::new()

function global:fastfetch { Write-Host -NoNewline (& $env:ISLE_EXE fetch | Out-String) }
function global:ai {
    $py = "$env:ISLE_AI\python\python.exe"
    if ($MyInvocation.ExpectingInput) { $input | Out-String | & $py -X utf8 "$env:ISLE_AI\ai.py" @args } else { & $py -X utf8 "$env:ISLE_AI\ai.py" @args }
}
function global:which { foreach ($c in Get-Command @args) { if ($c.Path) { $c.Path } elseif ($c.CommandType -eq 'Alias') { "$($c.Name): $($c.Definition)" } else { "$($c.Name): $($c.CommandType)" } } }
function global:touch { foreach ($f in $args) { if (Test-Path -LiteralPath $f) { (Get-Item -LiteralPath $f).LastWriteTime = Get-Date } else { $null = New-Item -ItemType File -Path $f } } }

# ls as eza shows it: folders first, icons, columns. Pipes, scripts and options get the real one.
Remove-Item Alias:ls -Force -ErrorAction SilentlyContinue
function global:ls {
    $plain = $args.Count -le 1 -and "$args" -notlike '-*'
    if (-not $plain -or $MyInvocation.PipelineLength -gt 1 -or $MyInvocation.ScriptName -or $MyInvocation.Line -match '=\s*ls\b|[({]\s*ls\b') { return Get-ChildItem @args }
    $e = [char]27
    $all = @(Get-ChildItem @args | Sort-Object @{ Expression = { -not $_.PSIsContainer } }, Name)
    if (-not $all) { return }
    $width = [math]::Max(20, [Console]::WindowWidth)
    $cells = foreach ($f in $all) {
        if ($f.PSIsContainer) { $i = 0xF07B; $c = '1;34' }
        else {
            switch -Regex ($f.Extension) {
                '^\.(exe|bat|cmd|ps1|msi)$' { $i = 0xF489; $c = '1;32'; break }
                '^\.(png|jpe?g|webp|gif|bmp|svg|ico)$' { $i = 0xF1C5; $c = '35'; break }
                '^\.(mp4|mkv|webm|mov|avi)$' { $i = 0xF1C8; $c = '35'; break }
                '^\.(mp3|flac|wav|ogg|m4a)$' { $i = 0xF1C7; $c = '36'; break }
                '^\.(zip|7z|rar|gz|tar|xz)$' { $i = 0xF1C6; $c = '31'; break }
                '^\.(rs|py|js|ts|lua|c|cpp|cs|html|css|json|toml|ya?ml)$' { $i = 0xF1C9; $c = '33'; break }
                default { $i = 0xF15B; $c = '0' }
            }
        }
        [pscustomobject]@{ Text = "$([char]$i) $($f.Name)"; Colour = $c }
    }
    $cells = @($cells)
    # As many columns as fit, filled from top to bottom.
    for ($rows = 1; $rows -lt $cells.Count; $rows++) {
        $sum = 0
        for ($k = 0; $k -lt $cells.Count; $k += $rows) { $sum += 2 + ($cells[$k..([math]::Min($k + $rows, $cells.Count) - 1)].Text | Measure-Object Length -Maximum).Maximum }
        if ($sum -le $width) { break }
    }
    $cols = for ($k = 0; $k -lt $cells.Count; $k += $rows) { ($cells[$k..([math]::Min($k + $rows, $cells.Count) - 1)].Text | Measure-Object Length -Maximum).Maximum }
    $cols = @($cols)
    $out = for ($r = 0; $r -lt $rows; $r++) {
        $l = ''
        for ($k = $r; $k -lt $cells.Count; $k += $rows) { $l += "$e[$($cells[$k].Colour)m$($cells[$k].Text.PadRight($cols[($k - $r) / $rows]))$e[0m  " }
        $l
    }
    Write-Host ($out -join "`n")
}

# The line editor behaves as in fish: suggestions from the history in grey, completion as a menu.
$rl = Get-Module PSReadLine
if (-not $rl -or $rl.Version -lt [version]'2.2') { Remove-Module PSReadLine -ErrorAction SilentlyContinue; Import-Module "$env:ISLE_SHELL\modules\PSReadLine" -ErrorAction SilentlyContinue; $rl = Get-Module PSReadLine }
if ($rl -and $rl.Version -ge [version]'2.2') {
    $e = [char]27
    Set-PSReadLineOption -EditMode Windows -PredictionSource History -PredictionViewStyle InlineView -HistoryNoDuplicates -HistorySearchCursorMovesToEnd -BellStyle None -ShowToolTips:$false -ContinuationPrompt '  ' -ExtraPromptLineCount 2 -Colors @{
        Command = "$e[97m"; Parameter = "$e[38;5;246m"; String = "$e[32m"; Operator = "$e[36m"; Variable = "$e[36m"; Number = "$e[33m"
        Comment = "$e[38;5;242m"; Error = "$e[31m"; InlinePrediction = "$e[38;5;242m"; Selection = "$e[30;47m"
    }
    $keys = @{
        Tab = 'MenuComplete'; 'Shift+Tab' = 'MenuComplete'; UpArrow = 'HistorySearchBackward'; DownArrow = 'HistorySearchForward'
        'Ctrl+f' = 'ForwardChar'; 'Ctrl+RightArrow' = 'ForwardWord'; 'Alt+RightArrow' = 'ForwardWord'; 'Ctrl+LeftArrow' = 'BackwardWord'; 'Alt+LeftArrow' = 'BackwardWord'
        'Ctrl+a' = 'BeginningOfLine'; 'Ctrl+e' = 'EndOfLine'; 'Ctrl+w' = 'BackwardKillWord'; 'Ctrl+u' = 'BackwardKillInput'; 'Ctrl+k' = 'KillLine'; 'Ctrl+y' = 'Yank'
        'Ctrl+d' = 'DeleteCharOrExit'; 'Ctrl+Backspace' = 'BackwardKillWord'; 'Alt+d' = 'KillWord'; 'Ctrl+z' = 'Undo'
    }
    foreach ($k in $keys.Keys) { Set-PSReadLineKeyHandler -Chord $k -Function $keys[$k] }
    # Once a command is sent, its prompt shrinks to the arrow.
    Set-PSReadLineKeyHandler -Chord Enter -ScriptBlock {
        $err = $null
        [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$null, [ref]$null, [ref]$err, [ref]$null)
        if (-not $err) {
            $global:__isle.small = $true
            try { [Microsoft.PowerShell.PSConsoleReadLine]::InvokePrompt() } finally { $global:__isle.small = $false }
        }
        [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()
    }
}
Show-IsleGreeting
