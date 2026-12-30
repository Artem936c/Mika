$ErrorActionPreference = 'Stop'

function Get-FirstStop([string]$Recording) {
    $previous = $null
    $held = $false
    foreach ($item in ($Recording -split ' ')) {
        if (-not $item) { continue }
        if ($item[0] -ceq 'U') { $held = $false }
        if ($item[0] -cne 'D') { continue }
        if ($held) { continue }
        $held = $true
        $ms = [long]$item.Substring(1)
        if ($null -ne $previous -and $ms -ge $previous -and $ms - $previous -le 600) {
            return $ms
        }
        $previous = $ms
    }
    return -1
}

for ($i = 0; $i -lt $args.Count; $i++) {
    $actual = Get-FirstStop $args[$i]
    [Console]::WriteLine("$i`t$actual")
}
