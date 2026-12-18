<#
.SYNOPSIS
Compute the Android versionCode for a four-part patcher version.
.DESCRIPTION
The minor, data, and revision components each take two decimal digits:
major * 1,000,000 + minor * 10,000 + data * 100 + revision. For example
2.1.4.3 becomes 2010403. This increases with every patcher release and
does not depend on a GitHub Actions workflow run number, which restarts at
1 when a new workflow file starts building releases.
#>
function Get-AndroidVersionCode {
    param(
        [Parameter(Mandatory)][string]$Version
    )
    if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)\.(\d+)$') {
        throw 'Use a patch version such as 1.6.1.1'
    }
    $major = [long]$Matches[1]
    $minor = [long]$Matches[2]
    $data = [long]$Matches[3]
    $revision = [long]$Matches[4]
    if ($minor -gt 99 -or $data -gt 99 -or $revision -gt 99) {
        throw "Android versionCode needs minor, data and revision below 100: $Version"
    }
    $code = $major * 1000000 + $minor * 10000 + $data * 100 + $revision
    if ($code -lt 1 -or $code -gt 2100000000) {
        throw "Android versionCode is out of range for $Version`: $code"
    }
    return [int]$code
}
