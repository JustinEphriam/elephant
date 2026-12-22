package main

import (
	"fmt"
	"os"
	"runtime"
	"strconv"
	"sync"
)

func computeRows(yStart, yEnd, size int) (uint64, uint64) {
	const maxIter = 100
	inv := 2.0 / float64(size)
	var inSet, totalIters uint64
	for y := yStart; y < yEnd; y++ {
		ci := float64(y)*inv - 1.0
		for x := 0; x < size; x++ {
			cr := float64(x)*inv - 1.5
			var zr, zi float64
			iter := 0
			for iter < maxIter {
				zr2 := zr * zr
				zi2 := zi * zi
				if zr2+zi2 > 4.0 {
					break
				}
				zi = 2.0*zr*zi + ci
				zr = zr2 - zi2 + cr
				iter++
			}
			totalIters += uint64(iter)
			if iter == maxIter {
				inSet++
			}
		}
	}
	return inSet, totalIters
}

func main() {
	size := 4000
	if len(os.Args) > 1 {
		if n, err := strconv.Atoi(os.Args[1]); err == nil {
			size = n
		}
	}
	workers := runtime.NumCPU()
	chunk := (size + workers - 1) / workers
	results := make([][2]uint64, workers)
	var wg sync.WaitGroup
	for w := 0; w < workers; w++ {
		ys := w * chunk
		ye := ys + chunk
		if ye > size {
			ye = size
		}
		if ys < ye {
			wg.Add(1)
			go func(idx, y0, y1 int) {
				defer wg.Done()
				s, t := computeRows(y0, y1, size)
				results[idx] = [2]uint64{s, t}
			}(w, ys, ye)
		}
	}
	wg.Wait()
	var inSet, totalIters uint64
	for _, r := range results {
		inSet += r[0]
		totalIters += r[1]
	}
	fmt.Printf("in_set=%d total_iters=%d\n", inSet, totalIters)
}
