package main

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"os"
	"path/filepath"

	bolt "go.etcd.io/bbolt"
)

type seededStep struct {
	Kind           string
	Namespace, Key byte
	Value          uint32
	Width          int
	Checkpoint     bool
}

func seededOpen(path string) *bolt.DB {
	db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: 4096, NoSync: true, InitialMmapSize: 1 << 20})
	must(err)
	return db
}

func seededImage(tx *bolt.Tx, n int) []uint64 {
	// Check uses the current freelist, which includes pages pending behind old readers.
	for err := range tx.Check() {
		must(err)
	}
	return seededRecords(tx, n)
}

func seededRecords(tx *bolt.Tx, n int) []uint64 {
	root := tx.Bucket([]byte("root"))
	var result []uint64
	for i := 0; i < n; i++ {
		b := root.Bucket([]byte{byte(i)})
		offset := len(result)
		result = append(result, b.Sequence(), 0)
		must(b.ForEach(func(k, v []byte) error {
			result[offset+1]++
			result = append(result, uint64(k[0]), uint64(binary.BigEndian.Uint32(v)))
			return nil
		}))
	}
	return result
}

func seededQuery(b *bolt.Bucket, op string, key []byte) []uint64 {
	c := b.Cursor()
	var result []uint64
	add := func(k, v []byte) {
		if k != nil {
			var data uint64
			if v != nil {
				data = uint64(binary.BigEndian.Uint32(v))
			}
			result = append(result, uint64(k[0]), data)
		}
	}
	switch op {
	case "get":
		if v := b.Get(key); v != nil {
			add(key, v)
		}
	case "range", "cursor":
		k, v := c.First()
		if op == "range" {
			k, v = c.Seek(key)
		}
		for ; k != nil; k, v = c.Next() {
			add(k, v)
		}
	case "seek":
		add(c.Seek(key))
	case "next":
		if k, _ := c.Seek(key); k != nil {
			add(c.Next())
		}
	case "prev":
		if k, _ := c.Seek(key); k != nil {
			add(c.Prev())
		} else {
			add(c.Last())
		}
	case "bucket":
		add(c.Seek(key))
	default:
		panic(op)
	}
	return result
}

func seededReplay(dir string) {
	var input struct {
		Names int
		Steps []seededStep
	}
	data, err := os.ReadFile(filepath.Join(dir, "input"))
	must(err)
	must(json.Unmarshal(data, &input))
	out, err := os.Create(filepath.Join(dir, "go"))
	must(err)
	encoder := json.NewEncoder(out)
	path := filepath.Join(dir, "go.db")
	dest := filepath.Join(dir, "go.copy")
	db := seededOpen(path)
	must(db.Update(func(tx *bolt.Tx) error {
		r, err := tx.CreateBucket([]byte("root"))
		must(err)
		for i := 0; i < input.Names; i++ {
			_, err = r.CreateBucket([]byte{byte(i)})
			must(err)
		}
		return nil
	}))
	for i, s := range input.Steps {
		ns, key := []byte{s.Namespace}, []byte{s.Key}
		value := make([]byte, s.Width)
		binary.BigEndian.PutUint32(value, s.Value)
		var answer []uint64
		switch s.Kind {
		case "put", "delete", "next_sequence", "create_bucket", "reader-pin":
			var reader *bolt.Tx
			var before []uint64
			if s.Kind == "reader-pin" {
				reader, err = db.Begin(false)
				must(err)
				before = seededImage(reader, input.Names)
				w, err := db.Begin(true)
				must(err)
				must(w.Bucket([]byte("root")).Bucket(ns).Put(key, []byte("undo")))
				must(w.Rollback())
			}
			must(db.Update(func(tx *bolt.Tx) error {
				r := tx.Bucket([]byte("root"))
				b := r.Bucket(ns)
				switch s.Kind {
				case "delete":
					return b.Delete(key)
				case "next_sequence":
					_, err := b.NextSequence()
					return err
				case "create_bucket":
					_, err := r.CreateBucketIfNotExists(ns)
					return err
				default:
					return b.Put(key, value)
				}
			}))
			if reader != nil {
				after := seededRecords(reader, input.Names)
				if len(before) != len(after) {
					panic("pinned length")
				}
				for j, v := range before {
					if after[j] != v {
						panic("pinned state")
					}
				}
				must(reader.Rollback())
			}
		case "reopen":
		case "copy_file", "write_to":
			must(db.View(func(tx *bolt.Tx) error {
				if s.Kind == "copy_file" {
					if tx.CopyFile(dir, 0600) == nil {
						panic("directory overwritten")
					}
					return tx.CopyFile(dest, 0600)
				}
				var buf bytes.Buffer
				_, err := tx.WriteTo(&buf)
				must(err)
				return os.WriteFile(dest, buf.Bytes(), 0600)
			}))
		default:
			must(db.View(func(tx *bolt.Tx) error {
				r := tx.Bucket([]byte("root"))
				if s.Kind == "bucket" {
					answer = seededQuery(r, s.Kind, ns)
				} else {
					answer = seededQuery(r.Bucket(ns), s.Kind, key)
				}
				return nil
			}))
		}
		if s.Checkpoint || s.Kind == "reopen" {
			must(db.Close())
			db = seededOpen(path)
		}
		source := db
		if s.Kind == "copy_file" || s.Kind == "write_to" {
			source = seededOpen(dest)
		}
		must(source.View(func(tx *bolt.Tx) error {
			event := append([]uint64{uint64(i), uint64(len(answer) / 2)}, answer...)
			return encoder.Encode(append(event, seededImage(tx, input.Names)...))
		}))
		if source != db {
			must(source.Close())
			must(os.Remove(dest))
		}
	}
	must(db.Close())
	must(out.Close())
}
