class Gesture {
    static long firstStop(String recording) {
        long previous = -1;
        boolean held = false;
        for (String item : recording.split(" ")) {
            if (item.isEmpty()) continue;
            if (item.charAt(0) == 'U') held = false;
            if (item.charAt(0) != 'D') continue;
            if (held) continue;
            held = true;
            long ms = Long.parseLong(item.substring(1));
            if (previous >= 0 && ms >= previous && ms - previous <= 600) return ms;
            previous = ms;
        }
        return -1;
    }

    public static void main(String[] args) {
        for (int i = 0; i < args.length; ++i)
            System.out.println(i + "\t" + firstStop(args[i]));
    }
}
