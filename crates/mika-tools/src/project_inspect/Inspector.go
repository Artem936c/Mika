// Only this fixed helper is compiled. ParseFile receives text directly.
// No project package, imports, tests, directives or generators are run.
package main

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"go/parser"
	"go/scanner"
	"go/token"
	"os"
	"strings"
	"unicode/utf8"
)

type File struct {
	ID     int
	Format string
	Source string
}
type Request struct {
	Version string
	Audit   bool
	Files   []File
}
type Diagnostic struct {
	Code    string `json:"code"`
	Message string `json:"message"`
	Line    int    `json:"line"`
	Column  int    `json:"column"`
}
type Item struct {
	ID    int         `json:"id"`
	Hash  string      `json:"sha256"`
	OK    bool        `json:"ok"`
	Error *Diagnostic `json:"error"`
}
type Reply struct {
	Version string `json:"version"`
	Audit   bool   `json:"audit"`
	Control bool   `json:"control"`
	Files   []Item `json:"files"`
}

func inspect(source string, audit bool) *Diagnostic {
	flags := parser.SkipObjectResolution
	if audit {
		flags |= parser.AllErrors | parser.ParseComments
	}
	_, failure := parser.ParseFile(token.NewFileSet(), "unit.go", source, flags)
	if failure == nil {
		return nil
	}
	// Go sorts scanner errors by the names and rows provided in line
	// directives. Choose the earliest physical position in the input instead.
	errors := failure.(scanner.ErrorList)
	first := errors[0]
	for _, candidate := range errors[1:] {
		if candidate.Pos.Offset < first.Pos.Offset {
			first = candidate
		}
	}
	// Line directives in project text must never choose a file or row.
	if first.Pos.Offset < 0 || first.Pos.Offset > len(source) {
		panic("invalid source position")
	}
	before := source[:first.Pos.Offset]
	line := 1 + strings.Count(before, "\n")
	column := 1 + utf8.RuneCountInString(before[strings.LastIndexByte(before, '\n')+1:])
	message := []rune(first.Msg)
	if len(message) > 300 {
		message = message[:300]
	}
	return &Diagnostic{"GoSyntax", string(message), line, column}
}

func main() {
	data, err := os.ReadFile("sources.json")
	if err != nil {
		panic("missing input")
	}
	var in Request
	if json.Unmarshal(data, &in) != nil || len(in.Files) == 0 || len(in.Files) > 384 {
		panic("invalid request")
	}
	result := Reply{Version: in.Version, Audit: in.Audit}
	good := inspect("package demo\nfunc answer() int { return 42 }", in.Audit)
	bad := inspect("package demo\n//line a.go:420\nfunc answer() int { return sum(1,2 }", in.Audit)
	result.Control = good == nil && bad != nil && bad.Line == 3
	failed := false
	for _, file := range in.Files {
		if file.Format != "go" {
			panic("wrong parser")
		}
		problem := inspect(file.Source, in.Audit)
		hash := fmt.Sprintf("%x", sha256.Sum256([]byte(file.Source)))
		result.Files = append(result.Files, Item{file.ID, hash, problem == nil, problem})
		failed = failed || problem != nil
	}
	if json.NewEncoder(os.Stdout).Encode(result) != nil {
		panic("missing output")
	}
	if failed {
		os.Exit(1)
	}
}
