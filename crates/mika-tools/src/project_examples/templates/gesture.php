<?php
function firstStop(string $recording): int {
    $previous = null;
    $held = false;
    foreach (explode(' ', $recording) as $item) {
        if ($item === '') continue;
        if ($item[0] === 'U') $held = false;
        if ($item[0] !== 'D') continue;
        if ($held) continue;
        $held = true;
        $ms = (int)substr($item, 1);
        if ($previous !== null && $ms >= $previous && $ms - $previous <= 600) return $ms;
        $previous = $ms;
    }
    return -1;
}

foreach (array_slice($argv, 1) as $i => $recording) {
    echo $i, "\t", firstStop($recording), "\n";
}
