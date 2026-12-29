# SPDX-License-Identifier: AGPL-3.0-only
#Requires -Version 5.1
# Use only with the in-memory receipt returned by a verified creation.
[CmdletBinding(SupportsShouldProcess, ConfirmImpact = 'High')]
param(
    [Parameter(Mandatory)]
    [psobject] $Receipt,

    [switch] $Apply
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'
# Forward the receipt and common parameters to the shared checks. The inner
# script calls ShouldProcess once and only deletes the verified CIM instance.
& (Join-Path $PSScriptRoot 'Set-GenomeDockAria2Limit.ps1') @PSBoundParameters
