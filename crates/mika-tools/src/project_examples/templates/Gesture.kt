fun firstStop(recording: String): Long {
    var previous = -1L
    var held = false
    for (item in recording.split(" ")) {
        if (item.isEmpty()) continue
        if (item[0] == 'U') held = false
        if (item[0] != 'D') continue
        if (held) continue
        held = true
        val ms = item.substring(1).toLong()
        if (previous >= 0 && ms >= previous && ms - previous <= 600) return ms
        previous = ms
    }
    return -1L
}

fun main(args: Array<String>) {
    args.forEachIndexed { i, recording -> println("$i\t" + firstStop(recording)) }
}
