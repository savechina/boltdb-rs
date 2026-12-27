package main

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	bolt "go.etcd.io/bbolt"
	be "go.etcd.io/bbolt/errors"
	"io"
	"math/rand"
	"os"
	"strings"
)

// Same byte domains and duplicate-key rejection as quick_test.go, using
// -quick.count=5 -quick.seed=55 -quick.maxitems=32 for repeatable CI.
func quickInputs() [][][2]string {
	rng := rand.New(rand.NewSource(55))
	generate := func(min int) string {
		b := make([]byte, min+rng.Intn(1024-min))
		for i := range b {
			b[i] = byte(rng.Intn(255))
		}
		return hex.EncodeToString(b)
	}
	inputs := make([][][2]string, 5)
	for i := range inputs {
		n := 1 + rng.Intn(31)
		seen := map[string]bool{}
		for len(inputs[i]) < n {
			k := generate(1)
			if seen[k] {
				continue
			}
			seen[k] = true
			inputs[i] = append(inputs[i], [2]string{k, generate(0)})
		}
	}
	return inputs
}

func quickCase(path, name string, size int) any {
	results := [][][2]string{}
	root := []byte("widgets")
	decode := func(s string) []byte { v, err := hex.DecodeString(s); must(err); return v }
	for i, items := range quickInputs() {
		db, err := bolt.Open(fmt.Sprintf("%s-%d", path, i), 0600, &bolt.Options{PageSize: size})
		must(err)
		records := [][2]string{}
		add := func(k, v []byte) {
			if v == nil {
				panic("missing record")
			}
			records = append(records, [2]string{hex.EncodeToString(k), hex.EncodeToString(v)})
		}
		single := name == "TestBucket_Put_Single"
		must(db.Update(func(tx *bolt.Tx) error {
			b, e := tx.CreateBucket(root)
			must(e)
			if !single {
				for _, kv := range items {
					must(b.Put(decode(kv[0]), decode(kv[1])))
				}
			}
			return nil
		}))
		if single || name == "TestBucket_Delete_Quick" {
			for j, kv := range items {
				must(db.Update(func(tx *bolt.Tx) error {
					b := tx.Bucket(root)
					if single {
						return b.Put(decode(kv[0]), decode(kv[1]))
					}
					return b.Delete(decode(kv[0]))
				}))
				if single {
					must(db.View(func(tx *bolt.Tx) error {
						for _, kv := range items[:j+1] {
							k := decode(kv[0])
							add(k, tx.Bucket(root).Get(k))
						}
						return nil
					}))
				}
			}
		}
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket(root)
			switch name {
			case "TestBucket_Put_Multiple":
				for _, kv := range items {
					k := decode(kv[0])
					add(k, b.Get(k))
				}
			case "TestCursor_QuickCheck", "TestCursor_QuickCheck_Reverse":
				c := b.Cursor()
				start, step := c.First, c.Next
				if strings.HasSuffix(name, "_Reverse") {
					start, step = c.Last, c.Prev
				}
				for k, v := start(); k != nil; k, v = step() {
					add(k, v)
				}
			case "TestBucket_Delete_Quick":
				return b.ForEach(func(k, v []byte) error { add(k, v); return nil })
			}
			return nil
		}))
		must(db.Close())
		results = append(results, records)
	}
	return results
}

func cursorCase(db *bolt.DB, name string) any {
	root := []byte("widgets")
	repeat := name == "TestCursor_RepeatOperations"
	seek := name == "TestCursor_Seek_Large"
	del := name == "TestCursor_Delete"
	if repeat {
		root = []byte("data")
	}
	key := func(i int) []byte {
		if repeat {
			return []byte(fmt.Sprintf("%05d", i))
		}
		return binary.BigEndian.AppendUint64(nil, uint64(i))
	}
	limit, step, width := 1000, 1, 0
	if seek {
		limit, step = 10000, 2
	}
	if seek || del {
		width = 100
	}
	must(db.Update(func(tx *bolt.Tx) error {
		b, e := tx.CreateBucket(root)
		must(e)
		for i := 0; i < limit; i += step {
			k := key(i)
			v := make([]byte, width)
			if repeat {
				v = k
			}
			must(b.Put(k, v))
		}
		if del {
			_, e = b.CreateBucket([]byte("sub"))
		}
		return e
	}))
	out := []string{}
	record := func(k, v []byte) { out = append(out, hex.EncodeToString(k)) }
	if repeat || seek {
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket(root)
			if seek {
				c := b.Cursor()
				for i := 0; i < limit; i++ {
					record(c.Seek(key(i)))
				}
				return nil
			}
			for _, reverse := range []bool{false, true} {
				c := b.Cursor()
				start, n, forward, back := 2, 1007, c.Next, c.Prev
				if reverse {
					start, n, forward, back = 998, 1008, c.Prev, c.Next
				} else {
					record(c.First())
				}
				record(c.Seek(key(start)))
				for i := 0; i < n; i++ {
					record(forward())
				}
				for i := 0; i < 1009; i++ {
					record(back())
				}
				for i := 0; i < 999; i++ {
					record(forward())
				}
			}
			return nil
		}))
	} else {
		must(db.Update(func(tx *bolt.Tx) error {
			b := tx.Bucket(root)
			if del {
				c := b.Cursor()
				for k, _ := c.First(); bytes.Compare(k, key(500)) < 0; k, _ = c.Next() {
					if k == nil {
						panic("unexpected end")
					}
					record(k, nil)
					must(c.Delete())
				}
				c.Seek([]byte("sub"))
				if c.Delete() != be.ErrIncompatibleValue {
					panic("deleted bucket")
				}
				return nil
			}
			first := name == "TestCursor_First_EmptyPages"
			start, end := 200, 1000
			if first {
				start, end = 0, 600
			}
			for i := start; i < end; i++ {
				must(b.Delete(key(i)))
			}
			c := b.Cursor()
			begin, next := c.Last, c.Prev
			if first {
				begin, next = c.First, c.Next
			}
			for k, v := begin(); k != nil; k, v = next() {
				record(k, v)
			}
			return nil
		}))
		if del {
			must(db.View(func(tx *bolt.Tx) error { out = append(out, fmt.Sprint(tx.Bucket(root).Stats().KeyN)); return nil }))
		}
	}
	return out
}

type exportLimit struct {
	buf       bytes.Buffer
	remaining int
}

func (w *exportLimit) Write(p []byte) (int, error) {
	n := min(w.remaining, len(p))
	w.remaining -= n
	_, err := w.buf.Write(p[:n])
	must(err)
	if n < len(p) {
		return n, io.ErrUnexpectedEOF
	}
	return n, nil
}

func failedExport(db *bolt.DB, path, name string) any {
	must(db.Update(func(tx *bolt.Tx) error {
		b, e := tx.CreateBucket([]byte("widgets"))
		must(e)
		must(b.Put([]byte("foo"), []byte("bar")))
		return b.Put([]byte("baz"), []byte("bat"))
	}))
	limit := 3 * db.Info().PageSize
	msg := io.ErrUnexpectedEOF.Error()
	if name == "TestTx_CopyFile_Error_Meta" {
		limit = 0
		msg = "meta 0 copy: " + msg
	}
	w := &exportLimit{remaining: limit}
	must(db.View(func(tx *bolt.Tx) error {
		err := tx.Copy(w)
		if err == nil || err.Error() != msg {
			panic(fmt.Sprintf("wrong copy failure %v", err))
		}
		return tx.CopyFile(path+".copy", 0600)
	}))
	full, err := os.ReadFile(path + ".copy")
	must(err)
	if w.buf.Len() != limit || !bytes.Equal(full[:limit], w.buf.Bytes()) {
		panic("wrong prefix")
	}
	return w.buf.Len()
}
