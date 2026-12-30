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
    $RepoPath = (Resolve-Path (Join-Path $scriptDir "..")).Path
} else {
    $RepoPath = (Resolve-Path $RepoPath).Path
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
        [string]$WorkingDir = $RepoPath
    )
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
    [void]$proc.Start()
    $stdout = $proc.StandardOutput.ReadToEnd()
    $stderr = $proc.StandardError.ReadToEnd()
    $proc.WaitForExit()

    return [pscustomobject]@{
        ExitCode = $proc.ExitCode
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
$form.ClientSize = New-Object System.Drawing.Size(1020, 680)
$form.MinimumSize = New-Object System.Drawing.Size(780, 520)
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
$topPanel.Height = 46
$topPanel.BackColor = $bgPanel
$topPanel.Padding = New-Object System.Windows.Forms.Padding(10, 8, 10, 8)
$form.Controls.Add($topPanel)

$lblBranch = New-Object System.Windows.Forms.Label
$lblBranch.AutoSize = $true
$lblBranch.Location = New-Object System.Drawing.Point(12, 13)
$lblBranch.Font = $boldFont
$lblBranch.ForeColor = $accentCyan
$lblBranch.Text = "Ветка: ..."
$topPanel.Controls.Add($lblBranch)

$lblRepo = New-Object System.Windows.Forms.Label
$lblRepo.AutoSize = $true
$lblRepo.Location = New-Object System.Drawing.Point(210, 14)
$lblRepo.ForeColor = $fgMuted
$lblRepo.Text = $RepoPath
$topPanel.Controls.Add($lblRepo)

$topBtns = New-Object System.Windows.Forms.FlowLayoutPanel
$topBtns.Dock = "Right"
$topBtns.AutoSize = $true
$topBtns.FlowDirection = "RightToLeft"
$topBtns.WrapContents = $false
$topPanel.Controls.Add($topBtns)

$btnRefresh = New-Object System.Windows.Forms.Button
$btnRefresh.Text = "Обновить"
$btnRefresh.Size = New-Object System.Drawing.Size(96, 30)
Style-Button $btnRefresh $accentBlue
$topBtns.Controls.Add($btnRefresh)

$btnLog = New-Object System.Windows.Forms.Button
$btnLog.Text = "История"
$btnLog.Size = New-Object System.Drawing.Size(90, 30)
Style-Button $btnLog
$topBtns.Controls.Add($btnLog)

$btnStatus = New-Object System.Windows.Forms.Button
$btnStatus.Text = "Status"
$btnStatus.Size = New-Object System.Drawing.Size(80, 30)
Style-Button $btnStatus
$topBtns.Controls.Add($btnStatus)

$btnDiffAll = New-Object System.Windows.Forms.Button
$btnDiffAll.Text = "Diff всех"
$btnDiffAll.Size = New-Object System.Drawing.Size(86, 30)
Style-Button $btnDiffAll
$topBtns.Controls.Add($btnDiffAll)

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
$bottomPanel.Size = New-Object System.Drawing.Size(1020, 148)
$bottomPanel.BackColor = $bgPanel
$bottomPanel.Padding = New-Object System.Windows.Forms.Padding(10)
$form.Controls.Add($bottomPanel)

$lblCommit = New-Object System.Windows.Forms.Label
$lblCommit.Text = "Сообщение коммита (Ctrl+Enter — коммит):"
$lblCommit.AutoSize = $true
$lblCommit.Location = New-Object System.Drawing.Point(12, 8)
$lblCommit.ForeColor = $fgMuted
$bottomPanel.Controls.Add($lblCommit)

$txtCommit = New-Object System.Windows.Forms.TextBox
$txtCommit.Location = New-Object System.Drawing.Point(12, 29)
$txtCommit.Size = New-Object System.Drawing.Size(690, 28)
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
$btnCommit.Location = New-Object System.Drawing.Point(714, 27)
$btnCommit.Anchor = "Top,Right"
Style-Button $btnCommit $accentGrn
$bottomPanel.Controls.Add($btnCommit)

$btnPull = New-Object System.Windows.Forms.Button
$btnPull.Text = "Pull"
$btnPull.Size = New-Object System.Drawing.Size(84, 32)
$btnPull.Location = New-Object System.Drawing.Point(832, 27)
$btnPull.Anchor = "Top,Right"
Style-Button $btnPull
$bottomPanel.Controls.Add($btnPull)

$btnPush = New-Object System.Windows.Forms.Button
$btnPush.Text = "Push"
$btnPush.Size = New-Object System.Drawing.Size(84, 32)
$btnPush.Location = New-Object System.Drawing.Point(924, 27)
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
$txtCmd.Size = New-Object System.Drawing.Size(784, 28)
$txtCmd.Anchor = "Top,Left,Right"
$txtCmd.BackColor = $bgInput
$txtCmd.ForeColor = $fgText
$txtCmd.BorderStyle = "FixedSingle"
$txtCmd.Font = $monoFont
$bottomPanel.Controls.Add($txtCmd)

$btnRunCmd = New-Object System.Windows.Forms.Button
$btnRunCmd.Text = "Выполнить"
$btnRunCmd.Size = New-Object System.Drawing.Size(110, 28)
$btnRunCmd.Location = New-Object System.Drawing.Point(806, 112)
$btnRunCmd.Anchor = "Top,Right"
Style-Button $btnRunCmd $accentBlue
$bottomPanel.Controls.Add($btnRunCmd)

$btnClear = New-Object System.Windows.Forms.Button
$btnClear.Text = "Очистить"
$btnClear.Size = New-Object System.Drawing.Size(84, 28)
$btnClear.Location = New-Object System.Drawing.Point(924, 112)
$btnClear.Anchor = "Top,Right"
Style-Button $btnClear
$bottomPanel.Controls.Add($btnClear)

# Main split area: files left, output/diff right
$split = New-Object System.Windows.Forms.SplitContainer
$split.Dock = "Fill"
$split.SplitterDistance = 320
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
$fileList.BackColor = $bgInput
$fileList.ForeColor = $fgText
$fileList.BorderStyle = "None"
$fileList.Font = $monoFont
$split.Panel1.Controls.Add($fileList)
$fileList.BringToFront()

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
        $lines = $combined -split "`r?`n"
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
    if ($branchRes.ExitCode -eq 0) {
        $br = $branchRes.StdOut.Trim()
        if ([string]::IsNullOrEmpty($br)) { $br = "(detached HEAD)" }
        $lblBranch.Text = "Ветка: $br"
    } else {
        $lblBranch.Text = "Ветка: ?"
    }

    $stRes = Invoke-GitRaw @("status", "--porcelain=v1", "-uall")
    $fileList.Items.Clear()
    $script:CurrentFiles.Clear()

    if ($stRes.ExitCode -eq 0 -and -not [string]::IsNullOrWhiteSpace($stRes.StdOut)) {
        $lines = $stRes.StdOut -split "`r?`n" | Where-Object { $_.Length -ge 4 }
        foreach ($line in $lines) {
            $xy = $line.Substring(0, 2)
            $path = $line.Substring(3)
            if ($path -match ' -> (.+)$') {
                $path = $matches[1]
            }
            $script:CurrentFiles.Add([pscustomobject]@{
                Status = $xy
                Path   = $path
            })
            [void]$fileList.Items.Add("$xy  $path", $true)
        }
    }
    $lblFiles.Text = "Изменённые файлы ($($script:CurrentFiles.Count))"
}

function Show-SelectedFileDiff {
    $idx = $fileList.SelectedIndex
    if ($idx -lt 0 -or $idx -ge $script:CurrentFiles.Count) {
        return
    }
    $item = $script:CurrentFiles[$idx]
    if ($item.Status -eq "??") {
        $fullPath = Join-Path $RepoPath $item.Path
        $outputBox.Clear()
        Append-ColoredLine ("> Новый неотслеживаемый файл: " + $item.Path) $accentWarn
        if (Test-Path -LiteralPath $fullPath -PathType Leaf) {
            try {
                $info = Get-Item -LiteralPath $fullPath
                if ($info.Length -gt 256KB) {
                    Append-ColoredLine "(файл больше 256 КБ, показан не полностью)" $fgMuted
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

    $res = Invoke-GitRaw $gitArgs
    $isDiff = ($gitArgs[0] -eq "diff" -or $gitArgs[0] -eq "show")
    Show-Result $res -ColorizeDiff:$isDiff
    $txtCmd.Clear()
    Refresh-Repo
}

# Event handlers
$btnRefresh.Add_Click({ Refresh-Repo })
$btnAll.Add_Click({
    for ($i = 0; $i -lt $fileList.Items.Count; $i++) { $fileList.SetItemChecked($i, $true) }
})
$btnNone.Add_Click({
    for ($i = 0; $i -lt $fileList.Items.Count; $i++) { $fileList.SetItemChecked($i, $false) }
})
$fileList.Add_SelectedIndexChanged({ Show-SelectedFileDiff })
$btnStatus.Add_Click({
    $res = Invoke-GitRaw @("status")
    Show-Result $res
})
$btnDiffAll.Add_Click({
    $res = Invoke-GitRaw @("diff", "HEAD")
    Show-Result $res -ColorizeDiff
})
$btnLog.Add_Click({
    $res = Invoke-GitRaw @("log", "-n", "25", "--oneline", "--decorate", "--graph")
    Show-Result $res
})
$btnCommit.Add_Click({ Do-Commit })
$btnPull.Add_Click({
    $res = Invoke-GitRaw @("pull")
    Show-Result $res
    Refresh-Repo
})
$btnPush.Add_Click({
    $res = Invoke-GitRaw @("push")
    Show-Result $res
    Refresh-Repo
})
$btnRunCmd.Add_Click({ Do-CustomCommand })
$btnClear.Add_Click({ $outputBox.Clear() })

$txtCommit.Add_KeyDown({
    param($s, $e)
    if ($e.Control -and $e.KeyCode -eq [System.Windows.Forms.Keys]::Enter) {
        $e.SuppressKeyPress = $true
        Do-Commit
    }
})

$txtCmd.Add_KeyDown({
    param($s, $e)
    if ($e.KeyCode -eq [System.Windows.Forms.Keys]::Enter) {
        $e.SuppressKeyPress = $true
        Do-CustomCommand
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
    Refresh-Repo
    $logRes = Invoke-GitRaw @("log", "-n", "10", "--oneline", "--decorate")
    Show-Result $logRes
})

[void]$form.ShowDialog()
