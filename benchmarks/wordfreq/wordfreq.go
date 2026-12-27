package main

import (
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
)

type entry struct {
	word  string
	count int
}

func isWordByte(b byte) bool {
	return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') || (b >= '0' && b <= '9') || b == '_'
}

func buildVocab() []string {
	bases := []string{
		"alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
		"iota", "kappa", "lambda", "mu", "nu", "xi", "omicron", "pi",
		"rho", "sigma", "tau", "upsilon", "phi", "chi", "psi", "omega",
		"oak", "pine", "maple", "birch", "cedar", "spruce", "ash", "elm",
	}
	vocab := make([]string, 128)
	for i := 0; i < 128; i++ {
		base := bases[i%32]
		grp := i / 32
		if grp == 0 {
			vocab[i] = base
		} else {
			vocab[i] = fmt.Sprintf("%s%d", base, grp)
		}
	}
	return vocab
}

func buildCorpus(vocab []string, nWords int) string {
	var b strings.Builder
	b.Grow(nWords * 8)
	var state uint64 = 0x123456789ABCDEF0
	for i := 0; i < nWords; i++ {
		state = state*6364136223846793005 + 1442695040888963407
		r := int((state >> 33) & 0x7FFF)
		idx := (r * r) % 128
		if i > 0 {
			if i%12 == 0 {
				b.WriteString(", ")
			} else if i%29 == 0 {
				b.WriteString(". ")
			} else {
				b.WriteByte(' ')
			}
		}
		b.WriteString(vocab[idx])
	}
	return b.String()
}

func main() {
	nWords := 1500000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			nWords = v
		}
	}
	vocab := buildVocab()
	corpus := buildCorpus(vocab, nWords)
	counts := make(map[string]int, 128)
	n := len(corpus)
	i := 0
	for i < n {
		for i < n && !isWordByte(corpus[i]) {
			i++
		}
		start := i
		for i < n && isWordByte(corpus[i]) {
			i++
		}
		if i > start {
			counts[corpus[start:i]]++
		}
	}
	entries := make([]entry, 0, len(counts))
	for k, v := range counts {
		entries = append(entries, entry{k, v})
	}
	slices.SortFunc(entries, func(a, b entry) int {
		if a.count != b.count {
			return b.count - a.count
		}
		return strings.Compare(a.word, b.word)
	})
	var out strings.Builder
	fmt.Fprintf(&out, "distinct=%d", len(entries))
	top := 5
	if len(entries) < top {
		top = len(entries)
	}
	for k := 0; k < top; k++ {
		fmt.Fprintf(&out, " %s:%d", entries[k].word, entries[k].count)
	}
	fmt.Println(out.String())
}
