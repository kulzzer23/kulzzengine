param(
    [string]$RepoPath = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

if ([string]::IsNullOrWhiteSpace($RepoPath)) {
    $scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
    $script:RepoRoot = (Resolve-Path (Join-Path $scriptDir "..")).Path
} else {
    $cleaned = $RepoPath.Trim().Trim('"')
    $script:RepoRoot = (Resolve-Path -LiteralPath $cleaned).Path
}

$script:CmdHistory = New-Object System.Collections.Generic.List[string]
$script:HistoryIndex = -1
$script:CurrentFiles = New-Object System.Collections.Generic.List[object]

function Split-GitArgs {
    param([string]$InputLine)
    $result = New-Object System.Collections.Generic.List[string]
    if ([string]::IsNullOrWhiteSpace($InputLine)) {
        return ,$result.ToArray()
    }
    $pattern = '"((?:\\.|[^"\\])*)"|''([^'']*)''|(\S+)'
    $argMatches = [regex]::Matches($InputLine.Trim(), $pattern)
    foreach ($m in $argMatches) {
        if ($m.Groups[1].Success) {
            $val = $m.Groups[1].Value -replace '\\"', '"' -replace '\\\\', '\'
            $result.Add($val)
        } elseif ($m.Groups[2].Success) {
            $result.Add($m.Groups[2].Value)
        } else {
            $result.Add($m.Groups[3].Value)
        }
    }
    if ($result.Count -gt 0 -and $result[0].ToLowerInvariant() -eq "git") {
        $result.RemoveAt(0)
    }
    return ,$result.ToArray()
}

function Invoke-GitRaw {
    param(
        [string[]]$GitArgs,
        [string]$WorkingDir = ""
    )
    if ([string]::IsNullOrWhiteSpace($WorkingDir)) {
        $WorkingDir = $script:RepoRoot
    }

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = "git"
    $psi.WorkingDirectory = $WorkingDir
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $quotedArgs = New-Object System.Collections.Generic.List[string]
    $quotedArgs.Add("-c")
    $quotedArgs.Add("core.quotepath=false")
    foreach ($a in $GitArgs) {
        if ($a -match '[\s"]') {
            $escaped = $a -replace '(\\*)"', '$1$1\"'
            $escaped = $escaped -replace '(\\+)$', '$1$1'
            $quotedArgs.Add('"' + $escaped + '"')
        } elseif ($a.Length -eq 0) {
            $quotedArgs.Add('""')
        } else {
            $quotedArgs.Add($a)
        }
    }
    $psi.Arguments = ($quotedArgs -join " ")

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    try {
        [void]$proc.Start()
        # Async reads prevent stdout/stderr pipe deadlocks on large diffs or pushes.
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        $proc.WaitForExit()
        $stdout = $outTask.GetAwaiter().GetResult()
        $stderr = $errTask.GetAwaiter().GetResult()
        $exitCode = $proc.ExitCode
    } catch {
        $stdout = ""
        $stderr = "Ошибка запуска git: $($_.Exception.Message)"
        $exitCode = -1
    } finally {
        $proc.Dispose()
    }

    return [pscustomobject]@{
        ExitCode = $exitCode
        StdOut   = $stdout
        StdErr   = $stderr
        Command  = "git " + ($GitArgs -join " ")
    }
}

# Colors (dark neutral theme)
$bgWindow   = [System.Drawing.Color]::FromArgb(24, 26, 32)
$bgPanel    = [System.Drawing.Color]::FromArgb(32, 35, 44)
$bgInput    = [System.Drawing.Color]::FromArgb(20, 22, 27)
$fgText     = [System.Drawing.Color]::FromArgb(232, 234, 240)
$fgMuted    = [System.Drawing.Color]::FromArgb(154, 162, 178)
$accentBlue = [System.Drawing.Color]::FromArgb(56, 128, 220)
$accentGrn  = [System.Drawing.Color]::FromArgb(46, 155, 92)
$accentWarn = [System.Drawing.Color]::FromArgb(215, 165, 65)
$accentRed  = [System.Drawing.Color]::FromArgb(225, 95, 95)
$accentCyan = [System.Drawing.Color]::FromArgb(95, 195, 220)
$btnBg      = [System.Drawing.Color]::FromArgb(48, 53, 66)

$uiFont   = New-Object System.Drawing.Font("Segoe UI", 9.5)
$boldFont = New-Object System.Drawing.Font("Segoe UI", 9.5, [System.Drawing.FontStyle]::Bold)
$monoFont = New-Object System.Drawing.Font("Consolas", 9.5)

$form = New-Object System.Windows.Forms.Form
$form.Text = "KulzzEngine — Git GUI"
$form.AutoScaleMode = "None"
$form.ClientSize = New-Object System.Drawing.Size(1080, 700)
$form.MinimumSize = New-Object System.Drawing.Size(820, 520)
$form.StartPosition = "CenterScreen"
$form.BackColor = $bgWindow
$form.ForeColor = $fgText
$form.Font = $uiFont

function Style-Button {
    param(
        [System.Windows.Forms.Button]$Btn,
        [System.Drawing.Color]$BgColor = $btnBg
    )
    $Btn.FlatStyle = "Flat"
    $Btn.FlatAppearance.BorderSize = 0
    $Btn.BackColor = $BgColor
    $Btn.ForeColor = $fgText
    $Btn.Cursor = [System.Windows.Forms.Cursors]::Hand
    $Btn.Font = $boldFont
}

# Top header panel
$topPanel = New-Object System.Windows.Forms.Panel
$topPanel.Dock = "Top"
$topPanel.Size = New-Object System.Drawing.Size(1080, 48)
$topPanel.BackColor = $bgPanel
$topPanel.Padding = New-Object System.Windows.Forms.Padding(10, 8, 10, 8)
$form.Controls.Add($topPanel)

$topInfo = New-Object System.Windows.Forms.FlowLayoutPanel
$topInfo.Dock = "Fill"
$topInfo.FlowDirection = "LeftToRight"
$topInfo.WrapContents = $false
$topInfo.Padding = New-Object System.Windows.Forms.Padding(0, 5, 0, 0)
$topPanel.Controls.Add($topInfo)

$lblBranch = New-Object System.Windows.Forms.Label
$lblBranch.AutoSize = $true
$lblBranch.Font = $boldFont
$lblBranch.ForeColor = $accentCyan
$lblBranch.Margin = New-Object System.Windows.Forms.Padding(2, 0, 12, 0)
$lblBranch.Text = "Ветка: ..."
$topInfo.Controls.Add($lblBranch)

$lblSync = New-Object System.Windows.Forms.Label
$lblSync.AutoSize = $true
$lblSync.Font = $boldFont
$lblSync.ForeColor = $accentWarn
$lblSync.Margin = New-Object System.Windows.Forms.Padding(0, 0, 14, 0)
$lblSync.Text = ""
$topInfo.Controls.Add($lblSync)

$lblRepo = New-Object System.Windows.Forms.Label
$lblRepo.AutoSize = $true
$lblRepo.ForeColor = $fgMuted
$lblRepo.Text = $script:RepoRoot
$topInfo.Controls.Add($lblRepo)

$topBtns = New-Object System.Windows.Forms.FlowLayoutPanel
$topBtns.Dock = "Right"
$topBtns.AutoSize = $true
$topBtns.FlowDirection = "RightToLeft"
$topBtns.WrapContents = $false
$topPanel.Controls.Add($topBtns)

$btnRefresh = New-Object System.Windows.Forms.Button
$btnRefresh.Text = "Обновить"
$btnRefresh.Size = New-Object System.Drawing.Size(96, 30)
$btnRefresh.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnRefresh $accentBlue
$topBtns.Controls.Add($btnRefresh)

$btnLog = New-Object System.Windows.Forms.Button
$btnLog.Text = "История"
$btnLog.Size = New-Object System.Drawing.Size(88, 30)
$btnLog.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnLog
$topBtns.Controls.Add($btnLog)

$btnStatus = New-Object System.Windows.Forms.Button
$btnStatus.Text = "Status"
$btnStatus.Size = New-Object System.Drawing.Size(76, 30)
$btnStatus.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnStatus
$topBtns.Controls.Add($btnStatus)

$btnDiffAll = New-Object System.Windows.Forms.Button
$btnDiffAll.Text = "Diff всех"
$btnDiffAll.Size = New-Object System.Drawing.Size(84, 30)
$btnDiffAll.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnDiffAll
$topBtns.Controls.Add($btnDiffAll)

$btnBranches = New-Object System.Windows.Forms.Button
$btnBranches.Text = "Ветки"
$btnBranches.Size = New-Object System.Drawing.Size(72, 30)
$btnBranches.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnBranches
$topBtns.Controls.Add($btnBranches)

$btnStash = New-Object System.Windows.Forms.Button
$btnStash.Text = "Stash"
$btnStash.Size = New-Object System.Drawing.Size(72, 30)
$btnStash.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnStash
$topBtns.Controls.Add($btnStash)

$btnFetch = New-Object System.Windows.Forms.Button
$btnFetch.Text = "Fetch"
$btnFetch.Size = New-Object System.Drawing.Size(72, 30)
$btnFetch.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnFetch
$topBtns.Controls.Add($btnFetch)

$btnRelease = New-Object System.Windows.Forms.Button
$btnRelease.Text = "Релиз"
$btnRelease.Size = New-Object System.Drawing.Size(76, 30)
$btnRelease.Margin = New-Object System.Windows.Forms.Padding(6, 0, 0, 0)
Style-Button $btnRelease $accentGrn
$topBtns.Controls.Add($btnRelease)

# Status bar
$statusStrip = New-Object System.Windows.Forms.StatusStrip
$statusStrip.BackColor = $bgPanel
$statusStrip.ForeColor = $fgMuted
$statusLabel = New-Object System.Windows.Forms.ToolStripStatusLabel
$statusLabel.Text = "Готово"
$statusLabel.ForeColor = $fgMuted
[void]$statusStrip.Items.Add($statusLabel)
$form.Controls.Add($statusStrip)

# Bottom commit + manual command panel
$bottomPanel = New-Object System.Windows.Forms.Panel
$bottomPanel.Dock = "Bottom"
$bottomPanel.Size = New-Object System.Drawing.Size(1080, 150)
$bottomPanel.BackColor = $bgPanel
$form.Controls.Add($bottomPanel)

$lblCommit = New-Object System.Windows.Forms.Label
$lblCommit.Text = "Сообщение коммита (Ctrl+Enter — коммит):"
$lblCommit.AutoSize = $true
$lblCommit.Location = New-Object System.Drawing.Point(12, 8)
$lblCommit.ForeColor = $fgMuted
$bottomPanel.Controls.Add($lblCommit)

$txtCommit = New-Object System.Windows.Forms.TextBox
$txtCommit.Location = New-Object System.Drawing.Point(12, 29)
$txtCommit.Size = New-Object System.Drawing.Size(748, 28)
$txtCommit.Anchor = "Top,Left,Right"
$txtCommit.BackColor = $bgInput
$txtCommit.ForeColor = $fgText
$txtCommit.BorderStyle = "FixedSingle"
$txtCommit.Font = $uiFont
$bottomPanel.Controls.Add($txtCommit)

$chkAddAll = New-Object System.Windows.Forms.CheckBox
$chkAddAll.Text = "Все файлы (git add -A)"
$chkAddAll.Checked = $true
$chkAddAll.AutoSize = $true
$chkAddAll.Location = New-Object System.Drawing.Point(12, 62)
$chkAddAll.ForeColor = $fgText
$bottomPanel.Controls.Add($chkAddAll)

$btnCommit = New-Object System.Windows.Forms.Button
$btnCommit.Text = "Commit"
$btnCommit.Size = New-Object System.Drawing.Size(110, 32)
$btnCommit.Location = New-Object System.Drawing.Point(772, 27)
$btnCommit.Anchor = "Top,Right"
Style-Button $btnCommit $accentGrn
$bottomPanel.Controls.Add($btnCommit)

$btnPull = New-Object System.Windows.Forms.Button
$btnPull.Text = "Pull"
$btnPull.Size = New-Object System.Drawing.Size(84, 32)
$btnPull.Location = New-Object System.Drawing.Point(892, 27)
$btnPull.Anchor = "Top,Right"
Style-Button $btnPull
$bottomPanel.Controls.Add($btnPull)

$btnPush = New-Object System.Windows.Forms.Button
$btnPush.Text = "Push"
$btnPush.Size = New-Object System.Drawing.Size(84, 32)
$btnPush.Location = New-Object System.Drawing.Point(984, 27)
$btnPush.Anchor = "Top,Right"
Style-Button $btnPush $accentBlue
$bottomPanel.Controls.Add($btnPush)

$lblCmd = New-Object System.Windows.Forms.Label
$lblCmd.Text = "Своя git-команда (Enter — выполнить, ↑/↓ — история):"
$lblCmd.AutoSize = $true
$lblCmd.Location = New-Object System.Drawing.Point(12, 92)
$lblCmd.ForeColor = $fgMuted
$bottomPanel.Controls.Add($lblCmd)

$txtCmd = New-Object System.Windows.Forms.TextBox
$txtCmd.Location = New-Object System.Drawing.Point(12, 113)
$txtCmd.Size = New-Object System.Drawing.Size(842, 28)
$txtCmd.Anchor = "Top,Left,Right"
$txtCmd.BackColor = $bgInput
$txtCmd.ForeColor = $fgText
$txtCmd.BorderStyle = "FixedSingle"
$txtCmd.Font = $monoFont
$bottomPanel.Controls.Add($txtCmd)

$btnRunCmd = New-Object System.Windows.Forms.Button
$btnRunCmd.Text = "Выполнить"
$btnRunCmd.Size = New-Object System.Drawing.Size(110, 28)
$btnRunCmd.Location = New-Object System.Drawing.Point(864, 112)
$btnRunCmd.Anchor = "Top,Right"
Style-Button $btnRunCmd $accentBlue
$bottomPanel.Controls.Add($btnRunCmd)

$btnClear = New-Object System.Windows.Forms.Button
$btnClear.Text = "Очистить"
$btnClear.Size = New-Object System.Drawing.Size(84, 28)
$btnClear.Location = New-Object System.Drawing.Point(984, 112)
$btnClear.Anchor = "Top,Right"
Style-Button $btnClear
$bottomPanel.Controls.Add($btnClear)

# Main split area: files left (340px), output/diff right (rest)
$split = New-Object System.Windows.Forms.SplitContainer
$split.Dock = "Fill"
$split.Size = New-Object System.Drawing.Size(1080, 500)
$split.SplitterWidth = 5
$split.BackColor = $bgWindow
$form.Controls.Add($split)
$split.BringToFront()

# Left pane
$leftHeader = New-Object System.Windows.Forms.Panel
$leftHeader.Dock = "Top"
$leftHeader.Height = 32
$leftHeader.BackColor = $bgPanel
$split.Panel1.Controls.Add($leftHeader)

$lblFiles = New-Object System.Windows.Forms.Label
$lblFiles.Text = "Изменённые файлы (0)"
$lblFiles.AutoSize = $true
$lblFiles.Location = New-Object System.Drawing.Point(8, 7)
$lblFiles.Font = $boldFont
$lblFiles.ForeColor = $fgText
$leftHeader.Controls.Add($lblFiles)

$btnNone = New-Object System.Windows.Forms.Button
$btnNone.Text = "Снять"
$btnNone.Size = New-Object System.Drawing.Size(58, 24)
$btnNone.Dock = "Right"
Style-Button $btnNone
$btnNone.Font = New-Object System.Drawing.Font("Segoe UI", 8.5)
$leftHeader.Controls.Add($btnNone)

$btnAll = New-Object System.Windows.Forms.Button
$btnAll.Text = "Все"
$btnAll.Size = New-Object System.Drawing.Size(48, 24)
$btnAll.Dock = "Right"
Style-Button $btnAll
$btnAll.Font = New-Object System.Drawing.Font("Segoe UI", 8.5)
$leftHeader.Controls.Add($btnAll)

$fileList = New-Object System.Windows.Forms.CheckedListBox
$fileList.Dock = "Fill"
$fileList.CheckOnClick = $false
$fileList.IntegralHeight = $false
$fileList.BackColor = $bgInput
$fileList.ForeColor = $fgText
$fileList.BorderStyle = "None"
$fileList.Font = $monoFont
$split.Panel1.Controls.Add($fileList)
$fileList.BringToFront()

$fileMenu = New-Object System.Windows.Forms.ContextMenuStrip
$menuDiff = $fileMenu.Items.Add("Показать diff")
$menuStage = $fileMenu.Items.Add("Добавить в staged")
$menuUnstage = $fileMenu.Items.Add("Убрать из staged")
$menuDiscard = $fileMenu.Items.Add("Отменить рабочие изменения...")
[void]$fileMenu.Items.Add("-")
$menuCopyPath = $fileMenu.Items.Add("Копировать путь")
$menuReveal = $fileMenu.Items.Add("Показать в Проводнике")
$fileList.ContextMenuStrip = $fileMenu

# Right pane
$outputBox = New-Object System.Windows.Forms.RichTextBox
$outputBox.Dock = "Fill"
$outputBox.ReadOnly = $true
$outputBox.WordWrap = $false
$outputBox.BackColor = $bgInput
$outputBox.ForeColor = $fgText
$outputBox.BorderStyle = "None"
$outputBox.Font = $monoFont
$split.Panel2.Controls.Add($outputBox)

function Append-ColoredLine {
    param(
        [string]$Text,
        [System.Drawing.Color]$Color
    )
    $outputBox.SelectionStart = $outputBox.TextLength
    $outputBox.SelectionLength = 0
    $outputBox.SelectionColor = $Color
    $outputBox.AppendText($Text + "`r`n")
    $outputBox.SelectionColor = $fgText
}

function Set-Busy {
    param([string]$Message)
    $form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
    $statusLabel.Text = $Message
    $statusLabel.ForeColor = $accentWarn
    [System.Windows.Forms.Application]::DoEvents()
}

function Clear-Busy {
    $form.Cursor = [System.Windows.Forms.Cursors]::Default
}

function Show-ErrorText {
    param([string]$Message)
    Append-ColoredLine ("[ОШИБКА] " + $Message) $accentRed
    $statusLabel.Text = "Ошибка: $Message"
    $statusLabel.ForeColor = $accentRed
}

function Run-Safe {
    param([scriptblock]$Action)
    try {
        & $Action
    } catch {
        Clear-Busy
        Show-ErrorText $_.Exception.Message
    }
}

function Show-Result {
    param(
        $Res,
        [switch]$ColorizeDiff,
        [switch]$Append
    )
    if (-not $Append) {
        $outputBox.Clear()
    }
    Append-ColoredLine ("> " + $Res.Command) $accentWarn
    $combined = ""
    if (-not [string]::IsNullOrEmpty($Res.StdOut)) {
        $combined += $Res.StdOut
    }
    if (-not [string]::IsNullOrEmpty($Res.StdErr)) {
        if ($combined.Length -gt 0 -and -not $combined.EndsWith("`n")) {
            $combined += "`n"
        }
        $combined += $Res.StdErr
    }

    if ([string]::IsNullOrWhiteSpace($combined)) {
        Append-ColoredLine "(нет вывода)" $fgMuted
    } else {
        $lines = @($combined -split "`r?`n")
        foreach ($line in $lines) {
            $col = $fgText
            if ($ColorizeDiff) {
                if ($line.StartsWith("+") -and -not $line.StartsWith("+++")) {
                    $col = [System.Drawing.Color]::FromArgb(115, 220, 145)
                } elseif ($line.StartsWith("-") -and -not $line.StartsWith("---")) {
                    $col = $accentRed
                } elseif ($line.StartsWith("@@")) {
                    $col = $accentCyan
                } elseif ($line.StartsWith("diff ") -or $line.StartsWith("index ")) {
                    $col = $accentWarn
                }
            } elseif ($Res.ExitCode -ne 0) {
                $col = $accentRed
            }
            Append-ColoredLine $line $col
        }
    }

    $outputBox.SelectionStart = $outputBox.TextLength
    $outputBox.ScrollToCaret()

    $timeStr = (Get-Date).ToString("HH:mm:ss")
    $statusLabel.Text = "[$timeStr] exit $($Res.ExitCode) | $($Res.Command)"
    $statusLabel.ForeColor = if ($Res.ExitCode -eq 0) { $fgMuted } else { $accentRed }
}

function Refresh-Repo {
    $branchRes = Invoke-GitRaw @("branch", "--show-current")
    $branchName = ""
    if ($branchRes.ExitCode -eq 0) {
        $branchName = $branchRes.StdOut.Trim()
        if ([string]::IsNullOrEmpty($branchName)) { $branchName = "(detached HEAD)" }
        $lblBranch.Text = "Ветка: $branchName"
    } else {
        $lblBranch.Text = "Ветка: ?"
    }

    # Check ahead / behind vs upstream tracking branch.
    $syncRes = Invoke-GitRaw @("rev-list", "--left-right", "--count", "@{u}...HEAD")
    $script:AheadCount = 0
    $script:BehindCount = 0
    if ($syncRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($syncRes.StdOut)) {
        $parts = @($syncRes.StdOut.Trim() -split '\s+')
        if ($parts.Count -ge 2) {
            $script:BehindCount = [int]$parts[0]
            $script:AheadCount = [int]$parts[1]
        }
        if ($script:AheadCount -gt 0 -or $script:BehindCount -gt 0) {
            $lblSync.Text = "↑$($script:AheadCount) ↓$($script:BehindCount)"
            $lblSync.ForeColor = $accentWarn
            $btnPush.Text = if ($script:AheadCount -gt 0) { "Push ($($script:AheadCount))" } else { "Push" }
        } else {
            $lblSync.Text = "синхр."
            $lblSync.ForeColor = $accentGrn
            $btnPush.Text = "Push"
        }
    } else {
        $lblSync.Text = "(нет upstream)"
        $lblSync.ForeColor = $fgMuted
        $btnPush.Text = "Push"
    }

    $stRes = Invoke-GitRaw @("status", "--porcelain=v1", "-uall")
    $fileList.BeginUpdate()
    try {
        $fileList.Items.Clear()
        $script:CurrentFiles.Clear()

        if ($stRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($stRes.StdOut)) {
            $lines = @($stRes.StdOut -split "`r?`n" | Where-Object { $_.Length -ge 4 })
            foreach ($line in $lines) {
                $xy = $line.Substring(0, 2)
                $path = $line.Substring(3)
                if ($path -match ' -> (.+)$') {
                    $path = $Matches[1]
                }
                if ($path.StartsWith('"') -and $path.EndsWith('"') -and $path.Length -ge 2) {
                    $path = $path.Substring(1, $path.Length - 2)
                }
                $script:CurrentFiles.Add([pscustomobject]@{
                    Status = $xy
                    Path   = $path
                })
                [void]$fileList.Items.Add("$xy  $path", $true)
            }
        }
    } finally {
        $fileList.EndUpdate()
    }
    $lblFiles.Text = "Изменённые файлы ($($script:CurrentFiles.Count))"
}

function Show-Overview {
    $outputBox.Clear()
    if ($script:CurrentFiles.Count -eq 0) {
        Append-ColoredLine "Рабочее дерево чистое — незакоммиченных изменений нет." $accentGrn
    } else {
        Append-ColoredLine "Незакоммиченных файлов: $($script:CurrentFiles.Count) (кликните по файлу слева для diff)." $accentCyan
    }
    if ($script:AheadCount -gt 0) {
        Append-ColoredLine "" $fgText
        Append-ColoredLine "Не запушено в origin ($($script:AheadCount) коммит(а/ов)) — нажмите Push:" $accentWarn
        $unpushed = Invoke-GitRaw @("log", "--oneline", "--decorate", "@{u}..HEAD")
        Show-Result $unpushed -Append
    }
    Append-ColoredLine "" $fgText
    $logRes = Invoke-GitRaw @("log", "-n", "12", "--oneline", "--decorate")
    Show-Result $logRes -Append
}

function Show-SelectedFileDiff {
    $idx = $fileList.SelectedIndex
    if ($idx -lt 0 -or $idx -ge $script:CurrentFiles.Count) {
        return
    }
    $item = $script:CurrentFiles[$idx]
    if ($item.Status -eq "??") {
        $fullPath = Join-Path $script:RepoRoot $item.Path
        $outputBox.Clear()
        Append-ColoredLine ("> Новый неотслеживаемый файл: " + $item.Path) $accentWarn
        if (Test-Path -LiteralPath $fullPath -PathType Leaf) {
            try {
                $info = Get-Item -LiteralPath $fullPath
                if ($info.Length -gt 256KB) {
                    Append-ColoredLine "(файл больше 256 КБ, показано начало)" $fgMuted
                }
                $text = [System.IO.File]::ReadAllText($fullPath, [System.Text.Encoding]::UTF8)
                if ($text.Length -gt 20000) { $text = $text.Substring(0, 20000) }
                Append-ColoredLine $text $fgText
            } catch {
                Append-ColoredLine "Не удалось прочитать файл: $_" $accentRed
            }
        }
        return
    }

    $res = Invoke-GitRaw @("diff", "HEAD", "--", $item.Path)
    if ([string]::IsNullOrWhiteSpace($res.StdOut) -and $res.ExitCode -eq 0) {
        $res = Invoke-GitRaw @("diff", "--", $item.Path)
    }
    Show-Result $res -ColorizeDiff
}

function Do-Commit {
    $msg = $txtCommit.Text.Trim()
    if ([string]::IsNullOrWhiteSpace($msg)) {
        [System.Windows.Forms.MessageBox]::Show(
            "Введите сообщение коммита.",
            "Git GUI",
            [System.Windows.Forms.MessageBoxButtons]::OK,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        ) | Out-Null
        $txtCommit.Focus()
        return
    }

    Set-Busy "Выполняется git commit..."
    try {
        $outputBox.Clear()
        if ($chkAddAll.Checked) {
            $addRes = Invoke-GitRaw @("add", "-A")
            Show-Result $addRes -Append
            if ($addRes.ExitCode -ne 0) { return }
        } else {
            $selected = New-Object System.Collections.Generic.List[string]
            for ($i = 0; $i -lt $fileList.Items.Count; $i++) {
                if ($fileList.GetItemChecked($i)) {
                    $selected.Add($script:CurrentFiles[$i].Path)
                }
            }
            if ($selected.Count -eq 0) {
                [System.Windows.Forms.MessageBox]::Show(
                    "Отметьте хотя бы один файл или включите 'Все файлы (git add -A)'.",
                    "Git GUI",
                    [System.Windows.Forms.MessageBoxButtons]::OK,
                    [System.Windows.Forms.MessageBoxIcon]::Warning
                ) | Out-Null
                return
            }
            $addArgs = @("add", "--") + $selected.ToArray()
            $addRes = Invoke-GitRaw $addArgs
            Show-Result $addRes -Append
            if ($addRes.ExitCode -ne 0) { return }
        }

        $commitRes = Invoke-GitRaw @("commit", "-m", $msg)
        Show-Result $commitRes -Append
        if ($commitRes.ExitCode -eq 0) {
            $txtCommit.Clear()
        }
        Refresh-Repo
    } finally {
        Clear-Busy
    }
}

function Do-CustomCommand {
    $line = $txtCmd.Text.Trim()
    if ([string]::IsNullOrWhiteSpace($line)) {
        return
    }
    $script:CmdHistory.Add($line)
    $script:HistoryIndex = $script:CmdHistory.Count
    $gitArgs = Split-GitArgs $line
    if ($gitArgs.Count -eq 0) { return }

    Set-Busy ("Выполняется git " + ($gitArgs -join " ") + "...")
    try {
        $res = Invoke-GitRaw $gitArgs
        $isDiff = ($gitArgs[0] -eq "diff" -or $gitArgs[0] -eq "show")
        Show-Result $res -ColorizeDiff:$isDiff
        $txtCmd.Clear()
        Refresh-Repo
    } finally {
        Clear-Busy
    }
}

function Get-SelectedFile {
    $idx = $fileList.SelectedIndex
    if ($idx -lt 0 -or $idx -ge $script:CurrentFiles.Count) {
        return $null
    }
    return $script:CurrentFiles[$idx]
}

function Invoke-RepoAction {
    param(
        [string]$Message,
        [string[]]$GitArgs,
        [switch]$Refresh
    )
    Set-Busy $Message
    try {
        $res = Invoke-GitRaw $GitArgs
        $script:LastGitExitCode = $res.ExitCode
        Show-Result $res
        if ($Refresh) {
            Refresh-Repo
        }
    } finally {
        Clear-Busy
    }
}

function Show-TextPrompt {
    param(
        [string]$Title,
        [string]$Prompt,
        [string]$DefaultValue = ""
    )
    $dialog = New-Object System.Windows.Forms.Form
    $dialog.Text = $Title
    $dialog.ClientSize = New-Object System.Drawing.Size(440, 116)
    $dialog.StartPosition = "CenterParent"
    $dialog.FormBorderStyle = "FixedDialog"
    $dialog.MinimizeBox = $false
    $dialog.MaximizeBox = $false
    $dialog.BackColor = $bgWindow
    $dialog.ForeColor = $fgText
    $dialog.Font = $uiFont

    $label = New-Object System.Windows.Forms.Label
    $label.Text = $Prompt
    $label.AutoSize = $true
    $label.Location = New-Object System.Drawing.Point(12, 12)
    $dialog.Controls.Add($label)

    $txtInput = New-Object System.Windows.Forms.TextBox
    $txtInput.Text = $DefaultValue
    $txtInput.Location = New-Object System.Drawing.Point(12, 38)
    $txtInput.Size = New-Object System.Drawing.Size(416, 26)
    $txtInput.Anchor = "Top,Left,Right"
    $txtInput.BackColor = $bgInput
    $txtInput.ForeColor = $fgText
    $dialog.Controls.Add($txtInput)

    $ok = New-Object System.Windows.Forms.Button
    $ok.Text = "Продолжить"
    $ok.DialogResult = [System.Windows.Forms.DialogResult]::OK
    $ok.Size = New-Object System.Drawing.Size(112, 28)
    $ok.Location = New-Object System.Drawing.Point(196, 78)
    Style-Button $ok $accentBlue
    $dialog.Controls.Add($ok)

    $cancel = New-Object System.Windows.Forms.Button
    $cancel.Text = "Отмена"
    $cancel.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $cancel.Size = New-Object System.Drawing.Size(96, 28)
    $cancel.Location = New-Object System.Drawing.Point(316, 78)
    Style-Button $cancel
    $dialog.Controls.Add($cancel)
    $dialog.AcceptButton = $ok
    $dialog.CancelButton = $cancel
    $dialog.Add_Shown({ $txtInput.Focus(); $txtInput.SelectAll() })

    if ($dialog.ShowDialog($form) -eq [System.Windows.Forms.DialogResult]::OK) {
        return $txtInput.Text.Trim()
    }
    return $null
}

function Show-ReleaseDialog {
    param(
        [string]$DefaultVersion,
        [string]$ArchiveInfo
    )

    $dialog = New-Object System.Windows.Forms.Form
    $dialog.Text = "Создать GitHub Release"
    $dialog.ClientSize = New-Object System.Drawing.Size(520, 390)
    $dialog.StartPosition = "CenterParent"
    $dialog.FormBorderStyle = "FixedDialog"
    $dialog.MinimizeBox = $false
    $dialog.MaximizeBox = $false
    $dialog.BackColor = $bgWindow
    $dialog.ForeColor = $fgText
    $dialog.Font = $uiFont

    $versionLabel = New-Object System.Windows.Forms.Label
    $versionLabel.Text = "Версия (например, 1.2.3):"
    $versionLabel.AutoSize = $true
    $versionLabel.Location = New-Object System.Drawing.Point(14, 14)
    $dialog.Controls.Add($versionLabel)

    $versionInput = New-Object System.Windows.Forms.TextBox
    $versionInput.Text = $DefaultVersion
    $versionInput.Location = New-Object System.Drawing.Point(14, 38)
    $versionInput.Size = New-Object System.Drawing.Size(492, 26)
    $versionInput.BackColor = $bgInput
    $versionInput.ForeColor = $fgText
    $dialog.Controls.Add($versionInput)

    $notesLabel = New-Object System.Windows.Forms.Label
    $notesLabel.Text = "Описание релиза:"
    $notesLabel.AutoSize = $true
    $notesLabel.Location = New-Object System.Drawing.Point(14, 78)
    $dialog.Controls.Add($notesLabel)

    $notesInput = New-Object System.Windows.Forms.TextBox
    $notesInput.Location = New-Object System.Drawing.Point(14, 102)
    $notesInput.Size = New-Object System.Drawing.Size(492, 184)
    $notesInput.Multiline = $true
    $notesInput.AcceptsReturn = $true
    $notesInput.ScrollBars = "Vertical"
    $notesInput.Anchor = "Top,Bottom,Left,Right"
    $notesInput.BackColor = $bgInput
    $notesInput.ForeColor = $fgText
    $dialog.Controls.Add($notesInput)

    $archiveLabel = New-Object System.Windows.Forms.Label
    $archiveLabel.Text = "Будет загружен dist\KulzzEngine-win64.zip ($ArchiveInfo)"
    $archiveLabel.AutoSize = $true
    $archiveLabel.Location = New-Object System.Drawing.Point(14, 298)
    $archiveLabel.ForeColor = $fgMuted
    $dialog.Controls.Add($archiveLabel)

    $publish = New-Object System.Windows.Forms.Button
    $publish.Text = "Опубликовать"
    $publish.DialogResult = [System.Windows.Forms.DialogResult]::OK
    $publish.Size = New-Object System.Drawing.Size(116, 30)
    $publish.Location = New-Object System.Drawing.Point(264, 344)
    Style-Button $publish $accentGrn
    $dialog.Controls.Add($publish)

    $cancel = New-Object System.Windows.Forms.Button
    $cancel.Text = "Отмена"
    $cancel.DialogResult = [System.Windows.Forms.DialogResult]::Cancel
    $cancel.Size = New-Object System.Drawing.Size(96, 30)
    $cancel.Location = New-Object System.Drawing.Point(390, 344)
    Style-Button $cancel
    $dialog.Controls.Add($cancel)

    $dialog.AcceptButton = $publish
    $dialog.CancelButton = $cancel
    $dialog.Add_Shown({ $versionInput.Focus(); $versionInput.SelectAll() })

    if ($dialog.ShowDialog($form) -eq [System.Windows.Forms.DialogResult]::OK) {
        return [pscustomobject]@{
            Version = $versionInput.Text.Trim()
            Notes   = $notesInput.Text.Trim()
        }
    }
    return $null
}

function Get-GitHubRepository {
    $remoteRes = Invoke-GitRaw @("remote", "get-url", "origin")
    if ($remoteRes.ExitCode -ne 0) {
        throw "Не удалось определить URL origin: $($remoteRes.StdErr.Trim())"
    }

    $remoteUrl = $remoteRes.StdOut.Trim()
    if ($remoteUrl -notmatch '^(?:https://|ssh://(?:[^@/]+@)?|git@)github\.com[:/]([^/]+)/([^/]+?)(?:\.git)?/?$') {
        throw "origin должен указывать на репозиторий github.com; получено: $remoteUrl"
    }
    return [pscustomobject]@{
        Owner = $Matches[1]
        Name  = $Matches[2]
    }
}

function Get-GitHubToken {
    param([string]$Owner, [string]$Repository)

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = "git"
    $psi.Arguments = "credential fill"
    $psi.WorkingDirectory = $script:RepoRoot
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8
    $psi.EnvironmentVariables["GIT_TERMINAL_PROMPT"] = "0"
    $psi.EnvironmentVariables["GCM_INTERACTIVE"] = "never"

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    try {
        [void]$proc.Start()
        $outTask = $proc.StandardOutput.ReadToEndAsync()
        $errTask = $proc.StandardError.ReadToEndAsync()
        $proc.StandardInput.WriteLine("protocol=https")
        $proc.StandardInput.WriteLine("host=github.com")
        $proc.StandardInput.WriteLine("path=$Owner/$Repository.git")
        $proc.StandardInput.WriteLine()
        $proc.StandardInput.Close()
        $proc.WaitForExit()
        $credentialOutput = $outTask.GetAwaiter().GetResult()
        [void]$errTask.GetAwaiter().GetResult()
    } catch {
        throw "Не удалось получить учетные данные GitHub из Git Credential Manager: $($_.Exception.Message)"
    } finally {
        $proc.Dispose()
    }

    $credentials = @{}
    foreach ($line in ($credentialOutput -split "`r?`n")) {
        $separator = $line.IndexOf("=")
        if ($separator -gt 0) {
            $credentials[$line.Substring(0, $separator)] = $line.Substring($separator + 1)
        }
    }
    if (-not $credentials.ContainsKey("password") -or [string]::IsNullOrWhiteSpace($credentials["password"])) {
        throw "Не найдены учетные данные GitHub. Сначала выполните вход через Git Credential Manager."
    }
    return $credentials["password"]
}

function Do-CreateRelease {
    $zipPath = Join-Path $script:RepoRoot "dist\KulzzEngine-win64.zip"
    if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
        throw "Не найден архив сборки: $zipPath. Сначала выполните build_release.bat."
    }
    $zipFile = Get-Item -LiteralPath $zipPath
    if ($zipFile.Length -eq 0) {
        throw "Архив сборки пуст: $zipPath"
    }
    $archiveInfo = "{0:N1} МБ, обновлен {1}" -f ($zipFile.Length / 1MB), $zipFile.LastWriteTime.ToString("dd.MM.yyyy HH:mm")

    $defaultVersion = ""
    $manifestPath = Join-Path $script:RepoRoot "crates\render_client\Cargo.toml"
    if (Test-Path -LiteralPath $manifestPath -PathType Leaf) {
        $versionMatch = [regex]::Match(
            [System.IO.File]::ReadAllText($manifestPath),
            '(?m)^version\s*=\s*"([^"]+)"'
        )
        if ($versionMatch.Success) {
            $defaultVersion = $versionMatch.Groups[1].Value
        }
    }

    $releaseInput = Show-ReleaseDialog $defaultVersion $archiveInfo
    if ($null -eq $releaseInput) {
        return
    }
    if ($releaseInput.Version -notmatch '^[vV]?\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$') {
        [System.Windows.Forms.MessageBox]::Show(
            "Введите версию в формате 1.2.3, можно с префиксом v и суффиксом prerelease.",
            "Некорректная версия",
            [System.Windows.Forms.MessageBoxButtons]::OK,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        ) | Out-Null
        return
    }
    if ([string]::IsNullOrWhiteSpace($releaseInput.Notes)) {
        [System.Windows.Forms.MessageBox]::Show(
            "Введите описание релиза.",
            "Не заполнено описание",
            [System.Windows.Forms.MessageBoxButtons]::OK,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        ) | Out-Null
        return
    }

    $tag = "v" + ($releaseInput.Version -replace '^[vV]', '')
    $answer = [System.Windows.Forms.MessageBox]::Show(
        "Опубликовать GitHub Release '$tag' с архивом dist\KulzzEngine-win64.zip?",
        "Подтверждение публикации",
        [System.Windows.Forms.MessageBoxButtons]::YesNo,
        [System.Windows.Forms.MessageBoxIcon]::Question
    )
    if ($answer -ne [System.Windows.Forms.DialogResult]::Yes) {
        return
    }

    $repo = Get-GitHubRepository
    $headRes = Invoke-GitRaw @("rev-parse", "HEAD")
    if ($headRes.ExitCode -ne 0) {
        throw "Не удалось определить текущий коммит: $($headRes.StdErr.Trim())"
    }
    $token = Get-GitHubToken $repo.Owner $repo.Name
    $isPrerelease = ($releaseInput.Version -replace '\+.*$', '') -match '-'
    $headers = @{
        Authorization          = "Bearer $token"
        Accept                 = "application/vnd.github+json"
        "X-GitHub-Api-Version" = "2022-11-28"
        "User-Agent"           = "KulzzEngine-Git-GUI"
    }
    $releaseBody = @{
        tag_name         = $tag
        name             = $tag
        body             = $releaseInput.Notes
        target_commitish = $headRes.StdOut.Trim()
        draft            = $false
        prerelease       = $isPrerelease
    }
    $jsonBody = [System.Text.Encoding]::UTF8.GetBytes(($releaseBody | ConvertTo-Json -Depth 4))
    $apiUrl = "https://api.github.com/repos/$($repo.Owner)/$($repo.Name)/releases"

    Set-Busy "Создание GitHub Release $tag..."
    $btnRelease.Enabled = $false
    try {
        try {
            $release = Invoke-RestMethod -Method Post -Uri $apiUrl -Headers $headers `
                -ContentType "application/json; charset=utf-8" -Body $jsonBody -ErrorAction Stop
        } catch {
            $details = $_.ErrorDetails.Message
            if ([string]::IsNullOrWhiteSpace($details)) { $details = $_.Exception.Message }
            throw "Не удалось создать GitHub Release: $details"
        }

        $uploadUrl = ($release.upload_url -split '\{', 2)[0]
        $assetName = [uri]::EscapeDataString($zipFile.Name)
        try {
            [void](Invoke-WebRequest -Method Post -Uri "$uploadUrl`?name=$assetName" -Headers $headers `
                -ContentType "application/zip" -InFile $zipPath -UseBasicParsing -ErrorAction Stop)
        } catch {
            $details = $_.ErrorDetails.Message
            if ([string]::IsNullOrWhiteSpace($details)) { $details = $_.Exception.Message }
            throw "Релиз $tag создан, но ZIP не удалось загрузить. Релиз: $($release.html_url). Ошибка: $details"
        }

        $outputBox.Clear()
        Append-ColoredLine "GitHub Release опубликован: $($release.html_url)" $accentGrn
        Append-ColoredLine "Тег: $tag" $accentCyan
        Append-ColoredLine "Архив: dist\KulzzEngine-win64.zip ($archiveInfo)" $fgText
        $statusLabel.Text = "Релиз $tag опубликован"
        $statusLabel.ForeColor = $accentGrn
    } finally {
        $btnRelease.Enabled = $true
        Clear-Busy
    }
}

function Show-Branches {
    $branchRes = Invoke-GitRaw @("branch", "--format=%(refname:short)")
    if ($branchRes.ExitCode -ne 0) {
        Show-Result $branchRes
        return
    }
    $currentRes = Invoke-GitRaw @("branch", "--show-current")
    $currentBranch = $currentRes.StdOut.Trim()
    $dialog = New-Object System.Windows.Forms.Form
    $dialog.Text = "Локальные ветки"
    $dialog.ClientSize = New-Object System.Drawing.Size(500, 390)
    $dialog.StartPosition = "CenterParent"
    $dialog.MinimumSize = New-Object System.Drawing.Size(420, 320)
    $dialog.BackColor = $bgWindow
    $dialog.ForeColor = $fgText
    $dialog.Font = $uiFont

    $label = New-Object System.Windows.Forms.Label
    $label.Text = "Текущая ветка: $currentBranch"
    $label.Dock = "Top"
    $label.Height = 30
    $label.Padding = New-Object System.Windows.Forms.Padding(10, 7, 0, 0)
    $label.ForeColor = $accentCyan
    $dialog.Controls.Add($label)

    $branches = New-Object System.Windows.Forms.ListBox
    $branches.Dock = "Fill"
    $branches.IntegralHeight = $false
    $branches.BackColor = $bgInput
    $branches.ForeColor = $fgText
    $branches.Font = $monoFont
    foreach ($name in ($branchRes.StdOut -split "`r?`n")) {
        $name = $name.Trim()
        if (-not [string]::IsNullOrWhiteSpace($name)) {
            [void]$branches.Items.Add($name)
        }
    }
    if (-not [string]::IsNullOrWhiteSpace($currentBranch)) {
        $branches.SelectedItem = $currentBranch
    }
    $dialog.Controls.Add($branches)
    $branches.BringToFront()

    $buttons = New-Object System.Windows.Forms.FlowLayoutPanel
    $buttons.Dock = "Bottom"
    $buttons.Height = 44
    $buttons.FlowDirection = "RightToLeft"
    $buttons.WrapContents = $false
    $buttons.Padding = New-Object System.Windows.Forms.Padding(6)
    $dialog.Controls.Add($buttons)
    $buttons.BringToFront()

    $close = New-Object System.Windows.Forms.Button
    $close.Text = "Закрыть"
    $close.Size = New-Object System.Drawing.Size(84, 28)
    Style-Button $close
    $close.Add_Click({ $dialog.Close() })
    $buttons.Controls.Add($close)

    $merge = New-Object System.Windows.Forms.Button
    $merge.Text = "Слить в текущую"
    $merge.Size = New-Object System.Drawing.Size(120, 28)
    Style-Button $merge $accentWarn
    $merge.Add_Click({
        $target = [string]$branches.SelectedItem
        if ([string]::IsNullOrWhiteSpace($target) -or $target -eq $currentBranch) {
            return
        }
        $status = Invoke-GitRaw @("status", "--porcelain")
        if ($status.ExitCode -ne 0) {
            Show-Result $status
            return
        }
        if (-not [string]::IsNullOrWhiteSpace($status.StdOut)) {
            [System.Windows.Forms.MessageBox]::Show(
                "Перед слиянием закоммитьте изменения или сохраните их в stash.",
                "Рабочее дерево не чистое",
                [System.Windows.Forms.MessageBoxButtons]::OK,
                [System.Windows.Forms.MessageBoxIcon]::Warning
            ) | Out-Null
            return
        }
        $answer = [System.Windows.Forms.MessageBox]::Show(
            "Влить ветку '$target' в '$currentBranch'?",
            "Подтверждение слияния",
            [System.Windows.Forms.MessageBoxButtons]::YesNo,
            [System.Windows.Forms.MessageBoxIcon]::Question
        )
        if ($answer -eq [System.Windows.Forms.DialogResult]::Yes) {
            Invoke-RepoAction "Слияние веток..." @("merge", "--no-edit", $target) -Refresh
            if ($script:LastGitExitCode -eq 0) {
                $dialog.Close()
            }
        }
    })
    $buttons.Controls.Add($merge)

    $switch = New-Object System.Windows.Forms.Button
    $switch.Text = "Переключиться"
    $switch.Size = New-Object System.Drawing.Size(110, 28)
    Style-Button $switch $accentBlue
    $switch.Add_Click({
        $target = [string]$branches.SelectedItem
        if ([string]::IsNullOrWhiteSpace($target) -or $target -eq $currentBranch) {
            return
        }
        $res = Invoke-GitRaw @("switch", $target)
        Show-Result $res
        if ($res.ExitCode -eq 0) {
            Refresh-Repo
            $dialog.Close()
        }
    })
    $buttons.Controls.Add($switch)

    $create = New-Object System.Windows.Forms.Button
    $create.Text = "Новая ветка"
    $create.Size = New-Object System.Drawing.Size(100, 28)
    Style-Button $create $accentGrn
    $create.Add_Click({
        $name = Show-TextPrompt "Новая ветка" "Название ветки:"
        if ([string]::IsNullOrWhiteSpace($name)) {
            return
        }
        $res = Invoke-GitRaw @("switch", "-c", $name)
        Show-Result $res
        if ($res.ExitCode -eq 0) {
            Refresh-Repo
            $dialog.Close()
        }
    })
    $buttons.Controls.Add($create)

    [void]$dialog.ShowDialog($form)
}

function Show-StashMenu {
    $menu = New-Object System.Windows.Forms.ContextMenuStrip
    $save = $menu.Items.Add("Сохранить изменения в stash...")
    $show = $menu.Items.Add("Показать список stash")
    [void]$menu.Items.Add("-")
    $apply = $menu.Items.Add("Применить последний stash")
    $pop = $menu.Items.Add("Применить и удалить последний stash...")

    $save.Add_Click({
        $message = Show-TextPrompt "Сохранить stash" "Подпись (необязательно):" "WIP"
        if ($null -eq $message) {
            return
        }
        $args = @("stash", "push", "-u")
        if (-not [string]::IsNullOrWhiteSpace($message)) {
            $args += @("-m", $message)
        }
        Invoke-RepoAction "Сохранение stash..." $args -Refresh
    })
    $show.Add_Click({
        $res = Invoke-GitRaw @("stash", "list", "--date=local", "--format=%gd — %cd — %s")
        Show-Result $res
    })
    $apply.Add_Click({
        Invoke-RepoAction "Применение stash..." @("stash", "apply") -Refresh
    })
    $pop.Add_Click({
        $answer = [System.Windows.Forms.MessageBox]::Show(
            "Применить stash@{0} и удалить его из списка? Если возникнут конфликты, Git сохранит изменения для ручного разрешения.",
            "Подтверждение stash pop",
            [System.Windows.Forms.MessageBoxButtons]::YesNo,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        )
        if ($answer -eq [System.Windows.Forms.DialogResult]::Yes) {
            Invoke-RepoAction "Применение stash..." @("stash", "pop") -Refresh
        }
    })
    [void]$menu.Show($btnStash, (New-Object System.Drawing.Point(0, $btnStash.Height)))
}

# Event handlers
$btnRefresh.Add_Click({
    Run-Safe {
        Refresh-Repo
        Show-Overview
    }
})
$btnAll.Add_Click({
    for ($i = 0; $i -lt $fileList.Items.Count; $i++) { $fileList.SetItemChecked($i, $true) }
})
$btnNone.Add_Click({
    for ($i = 0; $i -lt $fileList.Items.Count; $i++) { $fileList.SetItemChecked($i, $false) }
})
$fileList.Add_SelectedIndexChanged({ Run-Safe { Show-SelectedFileDiff } })
$btnStatus.Add_Click({
    Run-Safe {
        $res = Invoke-GitRaw @("status", "-sb")
        Show-Result $res
    }
})
$btnDiffAll.Add_Click({
    Run-Safe {
        $res = Invoke-GitRaw @("diff", "HEAD")
        Show-Result $res -ColorizeDiff
    }
})
$btnLog.Add_Click({
    Run-Safe {
        $res = Invoke-GitRaw @("log", "-n", "25", "--oneline", "--decorate", "--graph")
        Show-Result $res
    }
})
$btnCommit.Add_Click({ Run-Safe { Do-Commit } })
$btnPull.Add_Click({
    Run-Safe {
        Set-Busy "Выполняется git pull..."
        try {
            $res = Invoke-GitRaw @("pull")
            Show-Result $res
            Refresh-Repo
        } finally {
            Clear-Busy
        }
    }
})
$btnPush.Add_Click({
    Run-Safe {
        Set-Busy "Выполняется git push..."
        try {
            $res = Invoke-GitRaw @("push")
            if ($res.ExitCode -ne 0 -and $res.StdErr -match "no upstream branch") {
                $brRes = Invoke-GitRaw @("branch", "--show-current")
                $br = $brRes.StdOut.Trim()
                if (-not [string]::IsNullOrEmpty($br)) {
                    $res = Invoke-GitRaw @("push", "-u", "origin", $br)
                }
            }
            Show-Result $res
            Refresh-Repo
        } finally {
            Clear-Busy
        }
    }
})
$btnRunCmd.Add_Click({ Run-Safe { Do-CustomCommand } })
$btnClear.Add_Click({ $outputBox.Clear() })
$btnBranches.Add_Click({ Run-Safe { Show-Branches } })
$btnStash.Add_Click({ Run-Safe { Show-StashMenu } })
$btnFetch.Add_Click({
    Run-Safe {
        Invoke-RepoAction "Загрузка сведений с remote..." @("fetch", "--all", "--prune") -Refresh
    }
})
$btnRelease.Add_Click({ Run-Safe { Do-CreateRelease } })

$menuDiff.Add_Click({
    Run-Safe {
        Show-SelectedFileDiff
    }
})
$menuStage.Add_Click({
    Run-Safe {
        $item = Get-SelectedFile
        if ($null -ne $item) {
            Invoke-RepoAction "Добавление файла в staged..." @("add", "--", $item.Path) -Refresh
        }
    }
})
$menuUnstage.Add_Click({
    Run-Safe {
        $item = Get-SelectedFile
        if ($null -ne $item -and $item.Status -ne "??" -and $item.Status.Substring(0, 1) -ne " ") {
            Invoke-RepoAction "Убрать файл из staged..." @("reset", "-q", "HEAD", "--", $item.Path) -Refresh
        }
    }
})
$menuDiscard.Add_Click({
    Run-Safe {
        $item = Get-SelectedFile
        if ($null -eq $item -or $item.Status -eq "??" -or $item.Status.Substring(1, 1) -eq " ") {
            return
        }
        $answer = [System.Windows.Forms.MessageBox]::Show(
            "Отменить незастейдженные изменения в '$($item.Path)'? Файл будет восстановлен из index; действие нельзя отменить.",
            "Подтверждение отмены",
            [System.Windows.Forms.MessageBoxButtons]::YesNo,
            [System.Windows.Forms.MessageBoxIcon]::Warning
        )
        if ($answer -eq [System.Windows.Forms.DialogResult]::Yes) {
            Invoke-RepoAction "Восстановление файла из index..." @("restore", "--worktree", "--", $item.Path) -Refresh
        }
    }
})
$menuCopyPath.Add_Click({
    $item = Get-SelectedFile
    if ($null -ne $item) {
        [System.Windows.Forms.Clipboard]::SetText($item.Path)
        $statusLabel.Text = "Путь скопирован: $($item.Path)"
        $statusLabel.ForeColor = $fgMuted
    }
})
$menuReveal.Add_Click({
    $item = Get-SelectedFile
    if ($null -ne $item) {
        $fullPath = Join-Path $script:RepoRoot $item.Path
        if (Test-Path -LiteralPath $fullPath) {
            Start-Process -FilePath "explorer.exe" -ArgumentList ("/select,`"$fullPath`"")
        }
    }
})
$fileList.Add_MouseDown({
    param($s, $e)
    if ($e.Button -eq [System.Windows.Forms.MouseButtons]::Right) {
        $index = $fileList.IndexFromPoint($e.Location)
        if ($index -ge 0) {
            $fileList.SelectedIndex = $index
            $item = Get-SelectedFile
            $isUntracked = $null -ne $item -and $item.Status -eq "??"
            $isStaged = $null -ne $item -and $item.Status.Substring(0, 1) -ne " " -and -not $isUntracked
            $hasWorktreeChanges = $null -ne $item -and -not $isUntracked -and $item.Status.Substring(1, 1) -ne " "
            $menuStage.Enabled = $null -ne $item
            $menuUnstage.Enabled = $isStaged
            $menuDiscard.Enabled = $hasWorktreeChanges
            $menuDiff.Enabled = $null -ne $item
            $menuCopyPath.Enabled = $null -ne $item
            $menuReveal.Enabled = $null -ne $item
        }
    }
})

$txtCommit.Add_KeyDown({
    param($s, $e)
    if ($e.Control -and $e.KeyCode -eq [System.Windows.Forms.Keys]::Enter) {
        $e.SuppressKeyPress = $true
        Run-Safe { Do-Commit }
    }
})

$txtCmd.Add_KeyDown({
    param($s, $e)
    if ($e.KeyCode -eq [System.Windows.Forms.Keys]::Enter) {
        $e.SuppressKeyPress = $true
        Run-Safe { Do-CustomCommand }
    } elseif ($e.KeyCode -eq [System.Windows.Forms.Keys]::Up) {
        if ($script:CmdHistory.Count -gt 0 -and $script:HistoryIndex -gt 0) {
            $script:HistoryIndex--
            $txtCmd.Text = $script:CmdHistory[$script:HistoryIndex]
            $txtCmd.SelectionStart = $txtCmd.Text.Length
            $e.SuppressKeyPress = $true
        }
    } elseif ($e.KeyCode -eq [System.Windows.Forms.Keys]::Down) {
        if ($script:HistoryIndex -lt $script:CmdHistory.Count - 1) {
            $script:HistoryIndex++
            $txtCmd.Text = $script:CmdHistory[$script:HistoryIndex]
            $txtCmd.SelectionStart = $txtCmd.Text.Length
        } else {
            $script:HistoryIndex = $script:CmdHistory.Count
            $txtCmd.Clear()
        }
        $e.SuppressKeyPress = $true
    }
})

$form.Add_Shown({
    Run-Safe {
        # Set min sizes and SplitterDistance AFTER form is laid out at full size.
        if ($split.Width -gt 600) {
            $split.Panel1MinSize = 180
            $split.Panel2MinSize = 320
            $split.SplitterDistance = 340
        }
        Refresh-Repo
        Show-Overview
    }
})

[void]$form.ShowDialog()
