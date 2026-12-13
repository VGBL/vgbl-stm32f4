#Requires -Version 7.2
<#
.SYNOPSIS
Exchange Classic CAN frames with the Nucleo-F446RE bootloader over ST-Link.
.EXAMPLE
./tools/can-stlink.ps1 -Frames '02 10 02', '03 22 69 6A'
#>
[CmdletBinding()]
param(
    [ValidatePattern('^[a-fA-F0-9]{4}:[a-fA-F0-9]{4}:[a-zA-Z0-9_-]+$')]
    [string] $Probe,
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string[]] $Frames
)

$ErrorActionPreference = 'Stop'
$probeArgs = @('--chip', 'STM32F446RETx')
if ($Probe) { $probeArgs += @('--probe', $Probe) }
foreach ($frame in $Frames) {
    if (($frame -replace ' ', '') -notmatch '^(?:[0-9A-Fa-f]{2}){1,8}$') {
        throw "Expected 1 to 8 hex bytes per CAN frame, got '$frame'"
    }
}

$logDir = Join-Path $PSScriptRoot '../target'
$null = New-Item -ItemType Directory -Path $logDir -Force
$log = Join-Path $logDir "can-gdb-$PID.log"
$client = $null
$server = $null
$attached = $false

function Send-DebugBytes([string] $text) {
    $raw = [Text.Encoding]::ASCII.GetBytes($text)
    $stream.Write($raw,0,$raw.Length)
}

function Read-DebugByte {
    $v = $stream.ReadByte()
    if ($v -lt 0) {throw 'Debugger disconnected'}
    return [char]$v
}

function Read-DebugReply {
    do { $v = Read-DebugByte } while ($v -ne '$')
    $reply = ''
    $sum = 0
    while (($v = Read-DebugByte) -ne '#') {
        $reply += $v
        $sum += [int]$v
    }
    $crc = [string](Read-DebugByte) + (Read-DebugByte)
    if (($sum -band 255) -ne [Convert]::ToByte($crc,16)) {throw 'Invalid debugger checksum'}
    Send-DebugBytes '+'
    if ($reply -cmatch '^E[0-9a-fA-F]{2}$') {throw "Target access error $reply"}
    $decoded = ''
    for ($n = 0; $n -lt $reply.Length; $n++) {
        if ($reply[$n] -eq '*') {
            $n++
            $decoded += [string]$decoded[-1] * ([int]$reply[$n] - 29)
        } else { $decoded += $reply[$n] }
    }
    return $decoded
}

function Invoke-DebugCommand([string]$command, [int]$runMs = 0) {
    $sum = 0
    foreach ($c in $command.ToCharArray()) {$sum += [int]$c}
    Send-DebugBytes ('$' + $command + '#' + ($sum -band 255).ToString('x2'))
    if ((Read-DebugByte) -ne '+') {throw "Unacknowledged debugger command $command"}
    if ($runMs) {
        Start-Sleep -Milliseconds $runMs
        $stream.WriteByte(3)
    }
    return Read-DebugReply
}

function Read-Word([uint32]$address) {
    $hex = Invoke-DebugCommand ('m{0:x},4' -f $address)
    return [BitConverter]::ToUInt32([Convert]::FromHexString($hex),0)
}

function Set-DebugRegister([int]$index, [string]$value) {
    $reply = Invoke-DebugCommand ('P{0:x}={1}' -f $index,$value)
    if ($reply -ne 'OK') {throw "Cannot set register $index ($reply)"}
}

function Format-DebugWord([uint32]$word) {
    [Convert]::ToHexString([BitConverter]::GetBytes($word)).ToLowerInvariant()
}
# This probe-rs GDB server uses byte transfers. Single-step a word store for bxCAN.
function Write-Word([uint32]$address, [uint32]$word) {
    if ($address -notin @(0x40006400,0x4000641c,0x40006580,0x400065a0,0x400065a4,0x400065a8,0x400065ac)) {throw 'Unexpected peripheral address'}
    $saved = Invoke-DebugCommand 'g'
    $pc = [BitConverter]::ToUInt32([Convert]::FromHexString($saved.Substring(120,8)),0)
    if ($pc -lt 0x20000000 -or $pc -ge 0x20008000) {throw 'Core left the copy-up bootloader'}
    $old = Invoke-DebugCommand 'm20010000,2'
    try {
        if ((Invoke-DebugCommand 'M20010000,2:0860') -ne 'OK') {throw 'Cannot prepare 32-bit access'}
        Set-DebugRegister 0 (Format-DebugWord $word)
        Set-DebugRegister 1 (Format-DebugWord $address)
        Set-DebugRegister 15 (Format-DebugWord 0x20010000)
        $stop = Invoke-DebugCommand 's'
        $pc = Invoke-DebugCommand 'pf'
        if ($pc -ne '02000120') {throw "Unexpected PC $pc, stop $stop"}
    } finally {
        Set-DebugRegister 0 $saved.Substring(0,8)
        Set-DebugRegister 1 $saved.Substring(8,8)
        Set-DebugRegister 15 $saved.Substring(120,8)
        $null = Invoke-DebugCommand "M20010000,2:$old"
    }
}

function Resume-Core([int]$ms) {
    $reply = Invoke-DebugCommand 'c' $ms
    if ($reply -notmatch '^[ST]') {throw "Unexpected debug stop $reply"}
}

function Enable-Loopback {
    $mcr = Read-Word 0x40006400
    Write-Word 0x40006400 ($mcr -bor 1)
    if (!((Read-Word 0x40006404) -band 1)) {throw 'CAN init failed'}
    Write-Word 0x4000641c ((Read-Word 0x4000641c) -bor 0xc0000000u)
    Write-Word 0x40006400 $mcr
    if ((Read-Word 0x40006404) -band 1) {throw 'CAN failed to leave init'}
    if (((Read-Word 0x4000641c) -band 0xc0000000u) -ne 0xc0000000u) {throw 'Loopback unavailable'}
}

function Send-Frame([uint32]$id, [string]$data) {
    if (((Read-Word 0x4000641c) -band 0xc0000000u) -ne 0xc0000000u) {throw 'Not in silent loopback'}
    if (((Read-Word 0x4000640c) -band 3) -ne 0) {throw 'RX FIFO not empty before injection'}
    $bytes = [Convert]::FromHexString(($data -replace ' ','').PadRight(16,'C'))
    if (((Read-Word 0x40006408) -band 0x1c000000) -ne 0x1c000000) {throw 'TX still occupied'}
    # Invalidate the previous TX0 ID so a suppressed response cannot replay stale data.
    Write-Word 0x40006580 0
    Write-Word 0x400065a4 8
    Write-Word 0x400065a8 ([BitConverter]::ToUInt32($bytes,0))
    Write-Word 0x400065ac ([BitConverter]::ToUInt32($bytes,4))
    Write-Word 0x400065a0 (($id -shl 3) -bor 5)
}

function Read-Frame([uint32]$base, [uint32]$id) {
    $ir = Read-Word $base
    $dlc = (Read-Word ($base+4)) -band 15
    if (($ir -shr 3) -ne $id -or ($ir -band 7) -ne 4 -or $dlc -ne 8) {throw ('Unexpected mailbox {0:x8} IR={1:x8} DLC={2}' -f $base,$ir,$dlc)}
    $l = Format-DebugWord (Read-Word ($base+8))
    $h = Format-DebugWord (Read-Word ($base+12))
    return ($l + $h).ToUpperInvariant()
}

function Format-Frame([string]$frame) {
    return ($frame -replace '(.{2})(?!$)', '$1 ')
}

function Invoke-CanFrame([string]$request) {
    if (((Read-Word 0x4000641c) -band 0xc0000000u) -ne 0xc0000000u) {
        Enable-Loopback
    }
    Send-Frame 0x18da10f9 $request
    if (((Read-Word 0x4000640c) -band 3) -ne 1) {throw "Did not receive $request"}
    $rx = Read-Frame 0x400065b0 0x18da10f9
    if ($rx -ne ($request -replace ' ','').PadRight(16,'C')) {throw "RX mismatch $rx"}
    Resume-Core 20
    if (((Read-Word 0x4000640c) -band 3) -ne 0) {throw 'RX FIFO was not drained'}
    if ((Read-Word 0x40006418) -ne 0) {throw 'CAN error status set'}
    $display = 'no frame'
    if ((Read-Word 0x40006580) -ne 0) {
        $display = Format-Frame (Read-Frame 0x40006580 0x18daf910)
    }
    'RX0 18DA10F9  {0}  |  TX0 18DAF910  {1}' -f (Format-Frame $rx),$display
}

function Show-State {
    $regs = Invoke-DebugCommand 'g'
    $pc = [BitConverter]::ToUInt32([Convert]::FromHexString($regs.Substring(120,8)),0)
    'PC={0:x8} VTOR={1:x8} MCR={2:x8} MSR={3:x8} TSR={4:x8} BTR={5:x8}' -f $pc,(Read-Word 0xe000ed08u),(Read-Word 0x40006400),(Read-Word 0x40006404),(Read-Word 0x40006408),(Read-Word 0x4000641c)
}

$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()
try {
    $arguments = @('gdb') + $probeArgs + @('--reset-halt', '--gdb-connection-string', "127.0.0.1:$port")
    $server = Start-Process -FilePath (Get-Command probe-rs).Source -ArgumentList $arguments `
        -PassThru -WindowStyle Hidden -RedirectStandardError $log -RedirectStandardOutput "$log.out"
    for ($i = 0; $i -lt 25; $i++) {
        if ($server.HasExited) {throw "probe-rs exited. $(Get-Content $log -Raw) $(Get-Content "$log.out" -Raw)"}
        try {
            $client = [Net.Sockets.TcpClient]::new('127.0.0.1', $port)
            break
        } catch {Start-Sleep -Milliseconds 200}
    }
    if (!$client) {throw "Debugger failed to start. See $log"}
    $attached = $true
    $client.NoDelay = $true
    $stream = $client.GetStream()
    $stream.ReadTimeout = 5000
    $stop = Invoke-DebugCommand '?'
    if ($stop -notmatch '^[ST]') {throw "Unexpected initial stop $stop"}
    Resume-Core 80
    Show-State
    if ((Read-Word 0xe000ed08u) -ne 0x20000000 -or
        (Read-Word 0x4000661c) -ne 1 -or
        (Read-Word 0x40006640) -ne 0xc6d087ccu -or
        (Read-Word 0x40006644) -ne 0xfffffffeu) {
        throw 'Expected the F446 CAN copy-up bootloader with an exact filter for 18DA10F9'
    }
    Enable-Loopback
    foreach ($frame in $Frames) {Invoke-CanFrame $frame}
    $null = Invoke-DebugCommand 'D'
} finally {
    if ($client) {$client.Dispose()}
    if ($server) {
        if (!$server.HasExited) {$server.Kill(); $server.WaitForExit()}
        $server.Dispose()
    }
    if ($attached) {
        & probe-rs reset @probeArgs
        if ($LASTEXITCODE -ne 0) {throw 'ST-Link reset failed. Reset the board to leave loopback.'}
        'Board reset out of loopback.'
    }
}
