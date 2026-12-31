// Fixture program for the page root.txt, see README.md. The page was written by
// hand: this file has not been compiled or run.
package main

import (
	"flag"
	"time"
)

type tags []string

func (t *tags) String() string     { return "" }
func (t *tags) Set(v string) error { *t = append(*t, v); return nil }

func main() {
	flag.Bool("color", true, "use colours")
	flag.String("config", "", "read settings from `file`")
	flag.Int("count", 5, "number of gizmos")
	flag.Bool("dry-run", false, "only print what would happen")
	flag.String("name", "world", "name to greet")
	flag.Float64("ratio", 0.5, "share to use")
	flag.Var(&tags{}, "tag", "add a tag, can be repeated")
	flag.Duration("timeout", 30*time.Second, "how long to wait")
	flag.Bool("v", false, "say more")
	flag.Parse()
}
