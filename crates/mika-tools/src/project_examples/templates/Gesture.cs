using System;

class Gesture {
    static long FirstStop(string recording) {
        long? previous = null;
        bool held = false;
        foreach (string item in recording.Split(' ', StringSplitOptions.RemoveEmptyEntries)) {
            if (item[0] == 'U') held = false;
            if (item[0] != 'D') continue;
            if (held) continue;
            held = true;
            long ms = long.Parse(item.Substring(1));
            if (ms >= previous && ms - previous <= 600) return ms;
            previous = ms;
        }
        return -1;
    }

    static void Main(string[] args) {
        for (int i = 0; i < args.Length; ++i)
            Console.WriteLine(i + "\t" + FirstStop(args[i]));
    }
}
