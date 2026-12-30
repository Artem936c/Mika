#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

static long long first_stop(const char *events) {
    long long previous = -1;
    bool held = false;
    while (*events) {
        char kind = *events++;
        char *end;
        long long ms = strtoll(events, &end, 10);
        events = *end ? end + 1 : end;
        if (kind == 'U') held = false;
        if (kind != 'D') continue;
        if (held) continue;
        held = true;
        if (previous >= 0 && ms >= previous && ms - previous <= 600) return ms;
        previous = ms;
    }
    return -1;
}

int main(int argc, char **argv) {
    for (int i = 1; i < argc; ++i)
        printf("%d\t%lld\n", i - 1, first_stop(argv[i]));
    return 0;
}
