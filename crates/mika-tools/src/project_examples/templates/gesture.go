package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

func firstStop(recording string) int64 {
	previous := int64(-1)
	held := false
	for _, item := range strings.Fields(recording) {
		if item[0] == 'U' && held {
			held = false
		}
		if item[0] != 'D' {
			continue
		}
		if held {
			continue
		}
		held = true
		ms, err := strconv.ParseInt(item[1:], 10, 64)
		if err != nil {
			panic(err)
		}
		if previous >= 0 && ms >= previous && ms-previous <= 600 {
			return ms
		}
		previous = ms
	}
	return -1
}

func main() {
	for index, recording := range os.Args[1:] {
		fmt.Printf("%d\t%d\n", index, firstStop(recording))
	}
}
