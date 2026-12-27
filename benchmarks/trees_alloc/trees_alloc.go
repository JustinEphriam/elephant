package main

import (
	"fmt"
	"os"
	"strconv"
)

type node struct {
	l *node
	r *node
}

func makeTree(depth int) *node {
	if depth == 0 {
		return &node{&node{}, &node{}}
	}
	return &node{makeTree(depth - 1), makeTree(depth - 1)}
}

func checkTree(n *node) int {
	if n.l == nil {
		return 0
	}
	return 1 + checkTree(n.l) + checkTree(n.r)
}

func main() {
	mode := "all"
	if len(os.Args) > 1 {
		mode = os.Args[1]
	}
	depth := 16
	if len(os.Args) > 2 {
		if v, err := strconv.Atoi(os.Args[2]); err == nil {
			depth = v
		}
	}
	iters := 8
	if len(os.Args) > 3 {
		if v, err := strconv.Atoi(os.Args[3]); err == nil {
			iters = v
		}
	}
	total := 0
	for i := 0; i < iters; i++ {
		t := makeTree(depth)
		total += checkTree(t)
	}
	fmt.Printf("%s=%d\n", mode, total)
}
