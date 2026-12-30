#include <iostream>
#include <optional>
#include <sstream>

static long long first_stop(const std::string &recording) {
    std::istringstream input(recording);
    std::optional<long long> previous;
    bool held = false;
    long long ms;
    char kind;
    while (input >> kind >> ms) {
        if (kind == 'U') held = false;
        if (kind != 'D') continue;
        if (held) continue;
        held = true;
        if (previous && ms >= *previous && ms - *previous <= 600) return ms;
        previous = ms;
    }
    return -1;
}

int main(int argc, char **argv) {
    for (int i = 1; i < argc; ++i)
        std::cout << i - 1 << '\t' << first_stop(argv[i]) << '\n';
}
