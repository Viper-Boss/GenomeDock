# SPDX-License-Identifier: AGPL-3.0-only
#Requires -Version 5.1
# Shared entry point for creation and the companion Remove script.
# Preview never loads NetQos. No automatic elevation or persistent state.
[CmdletBinding(DefaultParameterSetName = 'Create', SupportsShouldProcess, ConfirmImpact = 'High')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Create')]
    [string] $AriaPath,

    [Parameter(ParameterSetName = 'Create')]
    [string] $BitsPerSecond = '8000000',

    [Parameter(Mandatory, ParameterSetName = 'Undo')]
    [psobject] $Receipt,

    [switch] $Apply
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'
# Do not inherit profile defaults such as a remote CimSession or a different
# policy store. Only explicit command parameters may influence the provider.
$PSDefaultParameterValues = @{}
$store = 'ActiveStore'
$prefix = 'GenomeDock-Aria2-Temporary-'
$sessionId = [System.Management.Automation.Runspaces.Runspace]::DefaultRunspace.InstanceId
$undo = $PSCmdlet.ParameterSetName -eq 'Undo'

function Get-GenomeDockAriaHash([string] $Path) {
    # Check each component before descending. Reject devices, alternate data
    # streams, mapped drives, wildcards, environment variables and aliases.
    if ($Path -notmatch '\A[a-zA-Z]:\\(?:[^\\]+\\)*aria2c\.exe\z' -or
        $Path.Substring(2) -match '[\x00-\x1f:"*?<>/|%\[\]\u202a-\u202e\u2066-\u2069]' -or
        $Path -match '[. ]\\' -or $Path -match '\\(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|\s*\\)' -or
        [IO.Path]::GetFullPath($Path) -cne $Path) {
        throw 'Use a literal absolute path to a local aria2c.exe. No substitutions or wildcards.'
    }
    $root = [IO.Path]::GetPathRoot($Path)
    $drive = [IO.DriveInfo]::new($root)
    if ($drive.DriveType -ne [IO.DriveType]::Fixed) {
        throw 'Only a local fixed drive is supported.'
    }
    $part = $root
    foreach ($segment in $Path.Substring(3).Split('\')) {
        $part = [IO.Path]::Combine($part, $segment)
        if ([IO.File]::GetAttributes($part) -band [IO.FileAttributes]::ReparsePoint) {
            throw 'Reparse points, links and junctions are unsupported.'
        }
    }
    $file = [IO.FileInfo]::new($Path)
    if (-not $file.Exists -or $file.Length -eq 0) {
        throw 'Expected a non-empty local aria2c.exe file.'
    }
    # Use the same native file namespace as the checks above (no PSDrive).
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $stream = $file.OpenRead()
        try { return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
        finally { $stream.Dispose() }
    } finally { $sha.Dispose() }
}

function Assert-GenomeDockAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    try {
        $principal = [Security.Principal.WindowsPrincipal]::new($identity)
        if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
            throw 'Apply requires a reviewed, elevated administrator session. No changes made.'
        }
    } finally { $identity.Dispose() }
}

function Find-GenomeDockPolicy {
    # ActiveStore also contains effective policies from Group Policy and
    # persistent stores. Never use a name-only delete or edit existing rules.
    $local = @(NetQos\Get-NetQosPolicy -PolicyStore localhost -ErrorAction Stop)
    $active = @(NetQos\Get-NetQosPolicy -PolicyStore ActiveStore -ErrorAction Stop)
    foreach ($item in $local) {
        if ($item.Name -eq $name) { throw 'Name conflict in the local policy store.' }
    }
    foreach ($item in ($local + $active)) {
        if ($item.Name -ne $name -and
            ($item.Name -like ($prefix + '*') -or $item.AppPathNameMatchCondition -in @($AriaPath, 'aria2c.exe'))) {
            throw 'A GenomeDock temporary policy or an overlapping application rule already exists.'
        }
    }
    $matchesByName = @($active | Where-Object { $_.Name -eq $name })
    if ($matchesByName.Count -gt 1) { throw 'Ambiguous policy name. Stop for administrator review.' }
    if ($matchesByName.Count -eq 1) { return $matchesByName[0] }
}

function Assert-GenomeDockPolicy($Policy, [string] $Instance) {
    # ThrottleRateAction is the UInt64 CIM property, not the formatted
    # ThrottleRate string shown by Format-List.
    if ($null -eq $Policy -or $Policy -is [array] -or $Policy.Name -cne $name -or
        [string]::IsNullOrWhiteSpace($Instance) -or $Policy.InstanceID -isnot [string] -or
        $Policy.InstanceID -cne $Instance -or $Policy.ThrottleRateAction -isnot [UInt64] -or
        $Policy.Owner -cne 'PowerShell / WMI' -or
        -not [string]::Equals($Policy.AppPathNameMatchCondition, $AriaPath, [StringComparison]::OrdinalIgnoreCase) -or
        $Policy.ThrottleRateAction -ne $rate) {
        throw 'Policy identity, owner, path or rate mismatch. Stop for administrator review.'
    }
}

function Get-GenomeDockPolicySnapshot($Policy) {
    # Keep all raw CIM properties in the runspace so an edit to a different
    # criterion (ports, network profile, priority...) also prevents removal.
    $properties = [ordered]@{}
    foreach ($property in ($Policy.CimInstanceProperties | Sort-Object -Property Name)) {
        $properties.Add($property.Name, $property.Value)
    }
    if ($properties.Count -eq 0) { throw 'No CIM properties available for comparison.' }
    return [System.Management.Automation.PSSerializer]::Serialize($properties)
}

if ($undo) {
    if ($Receipt -is [array] -or $Receipt.PSObject.TypeNames[0] -cne 'GenomeDock.TemporaryAria2Limit' -or
        $Receipt.SessionId -ne $sessionId -or $Receipt.PolicyStore -cne $store -or
        $Receipt.Name -cnotmatch '\AGenomeDock-Aria2-Temporary-[a-f0-9]{32}\z' -or
        [string]::IsNullOrWhiteSpace($Receipt.InstanceID)) {
        throw 'Use the original successful creation receipt in the same PowerShell session.'
    }
    $name = [string]$Receipt.Name
    $key = 'GenomeDock_Qos_' + $name.Substring($prefix.Length)
    $saved = Get-Variable -Scope Global -Name $key -ValueOnly -ErrorAction SilentlyContinue
    if ($null -eq $saved -or -not [object]::ReferenceEquals($saved.Receipt, $Receipt) -or
        $saved.Name -cne $Receipt.Name -or $saved.InstanceID -cne $Receipt.InstanceID -or
        $saved.AriaPath -cne $Receipt.AriaPath -or $saved.FileSHA256 -cne $Receipt.FileSHA256 -or
        $saved.BitsPerSecond -ne $Receipt.BitsPerSecond) {
        throw 'Receipt was altered, already used or issued in a different session.'
    }
    $AriaPath = $Receipt.AriaPath
    $BitsPerSecond = [string]$Receipt.BitsPerSecond
    $operation = 'Remove'
} else {
    $name = $prefix + [Guid]::NewGuid().ToString('N')
    $key = 'GenomeDock_Qos_' + $name.Substring($prefix.Length)
    $operation = 'Create'
}
if ($BitsPerSecond -cnotmatch '\A[1-9][0-9]{0,19}\z') {
    throw 'Specify a positive decimal integer in bits per second.'
}
$rate = [UInt64]::Parse($BitsPerSecond, [Globalization.CultureInfo]::InvariantCulture)
$hash = Get-GenomeDockAriaHash $AriaPath
if ($undo -and $hash -cne $Receipt.FileSHA256) {
    throw 'The executable has changed. Stop for administrator review.'
}
if (-not $Apply -or $WhatIfPreference) {
    return [pscustomobject]@{
        Preview = $true
        Operation = $operation
        PolicyStore = $store
        Name = $name
        AriaPath = $AriaPath
        FileSHA256 = $hash
        BitsPerSecond = $rate
        SystemPoliciesChecked = $false
    }
}

Assert-GenomeDockAdmin
$system = [Environment]::GetFolderPath([Environment+SpecialFolder]::System)
$module = [IO.Path]::Combine($system, 'WindowsPowerShell\v1.0\Modules\NetQos\NetQos.psd1')
Import-Module -Name $module -Scope Local -ErrorAction Stop
$description = "$name | $AriaPath | $rate bit/s | $store"
if (-not $PSCmdlet.ShouldProcess($description, "$operation temporary outbound QoS policy")) { return }
if ((Get-GenomeDockAriaHash $AriaPath) -cne $hash) { throw 'The executable changed during confirmation.' }
$current = Find-GenomeDockPolicy
if ($undo) {
    if ($null -eq $current) { throw 'No matching active policy. Nothing removed.' }
    Assert-GenomeDockPolicy $current $saved.InstanceID
    if ((Get-GenomeDockPolicySnapshot $current) -cne $saved.Definition) {
        throw 'Policy settings changed after creation. Nothing removed.'
    }
    NetQos\Remove-NetQosPolicy -InputObject $current -Confirm:$false -ErrorAction Stop
    if ($null -ne (Find-GenomeDockPolicy)) { throw 'Removal not verified. Inspect ActiveStore.' }
    Remove-Variable -Scope Global -Name $key -Confirm:$false
    return [pscustomobject]@{ Removed = $true; Name = $name; PolicyStore = $store }
}
if ($null -ne $current) { throw 'An active policy has the same name. Nothing created.' }
if (Get-Variable -Scope Global -Name $key -ErrorAction SilentlyContinue) { throw 'Receipt name conflict.' }
$policy = @{
    Name = $name
    PolicyStore = $store
    AppPathNameMatchCondition = $AriaPath
    ThrottleRateActionBitsPerSecond = $rate
    Confirm = $false
    ErrorAction = 'Stop'
}
try {
    $created = NetQos\New-NetQosPolicy @policy
    Assert-GenomeDockPolicy $created $created.InstanceID
    $verified = Find-GenomeDockPolicy
    Assert-GenomeDockPolicy $verified $created.InstanceID
    $definition = Get-GenomeDockPolicySnapshot $verified
    if ((Get-GenomeDockAriaHash $AriaPath) -cne $hash) { throw 'The executable changed.' }
} catch {
    throw "Creation could not be verified. A policy may exist. Review ActiveStore manually: $name"
}
$record = [pscustomobject]@{
    PSTypeName = 'GenomeDock.TemporaryAria2Limit'
    SessionId = $sessionId
    Name = $name
    InstanceID = $created.InstanceID
    AriaPath = $AriaPath
    FileSHA256 = $hash
    BitsPerSecond = $rate
    PolicyStore = $store
}
# Keep an independent in-memory snapshot. Never deserialize a receipt from disk.
$snapshot = $record.PSObject.Copy()
$snapshot | Add-Member -MemberType NoteProperty -Name Receipt -Value $record
$snapshot | Add-Member -MemberType NoteProperty -Name Definition -Value $definition
New-Variable -Scope Global -Name $key -Value $snapshot -Confirm:$false
return $record
