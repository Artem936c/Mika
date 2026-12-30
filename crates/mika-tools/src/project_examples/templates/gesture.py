import sys


def first_stop(events):
    previous = None
    held = False
    for event in events.split():
        if event[0] == "U":
            held = False
        if event[0] != "D":
            continue
        if held:
            continue
        held = True
        ms = int(event[1:])
        if previous is not None and 0 <= ms - previous <= 600:
            return ms
        previous = ms
    return -1


for index, recording in enumerate(sys.argv[1:]):
    print(index, first_stop(recording), sep="\t")
