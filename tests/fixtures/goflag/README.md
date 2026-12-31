# Go flag package fixture

`root.txt` was written by hand, because Go was not installed. It follows what
`flag.PrintDefaults` prints. `app.go` is the program it stands for and has not
been compiled. With Go: `go run app.go -h 2> root.txt`, then change the first line
to `Usage of gizmo:`.
