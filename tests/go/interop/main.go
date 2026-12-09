package main

import (
	"encoding/json"
	"fmt"
	"os"

	bolt "go.etcd.io/bbolt"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}

func main() {
	mode, path := os.Args[1], os.Args[2]
	switch mode {
	case "write":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("users"))
			if err != nil {
				return err
			}
			must(b.Put([]byte("alice"), []byte("1")))
			must(b.Put([]byte("bob"), []byte("2")))
			n, err := tx.CreateBucket([]byte("nums"))
			if err != nil {
				return err
			}
			must(n.Put([]byte("n1"), []byte("100")))
			return nil
		}))
		must(db.Close())
	case "read":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		out := map[string]map[string]string{}
		must(db.View(func(tx *bolt.Tx) error {
			return tx.ForEach(func(name []byte, b *bolt.Bucket) error {
				m := map[string]string{}
				must(b.ForEach(func(k, v []byte) error {
					m[string(k)] = string(v)
					return nil
				}))
				out[string(name)] = m
				return nil
			})
		}))
		must(db.Close())
		enc, _ := json.Marshal(out)
		fmt.Println(string(enc))
	case "write_nested":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			root, err := tx.CreateBucket([]byte("root"))
			if err != nil {
				return err
			}
			child, err := root.CreateBucket([]byte("child"))
			if err != nil {
				return err
			}
			must(child.Put([]byte("ck"), []byte("cv")))
			must(root.SetSequence(7))
			return nil
		}))
		must(db.Close())
	case "read_nested":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		var ck string
		var seq uint64
		must(db.View(func(tx *bolt.Tx) error {
			root := tx.Bucket([]byte("root"))
			if root == nil {
				return fmt.Errorf("no root")
			}
			seq = root.Sequence()
			child := root.Bucket([]byte("child"))
			if child == nil {
				return fmt.Errorf("no child")
			}
			ck = string(child.Get([]byte("ck")))
			return nil
		}))
		must(db.Close())
		enc, _ := json.Marshal(map[string]interface{}{"child_key": ck, "root_seq": seq})
		fmt.Println(string(enc))
	case "write_large":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("big"))
			if err != nil {
				return err
			}
			for i := 0; i < 1000; i++ {
				k := fmt.Sprintf("key%06d", i)
				v := fmt.Sprintf("value%06d", i)
				must(b.Put([]byte(k), []byte(v)))
			}
			return nil
		}))
		must(db.Close())
	case "read_large":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		count := 0
		var first, last, sample string
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket([]byte("big"))
			if b == nil {
				return fmt.Errorf("no big bucket")
			}
			c := b.Cursor()
			for k, v := c.First(); k != nil; k, v = c.Next() {
				if count == 0 {
					first = string(k)
				}
				last = string(k)
				if string(k) == "key000500" {
					sample = string(v)
				}
				count++
			}
			return nil
		}))
		must(db.Close())
		enc, _ := json.Marshal(map[string]interface{}{"count": count, "first": first, "last": last, "sample": sample})
		fmt.Println(string(enc))
	case "write_big":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("big"))
			if err != nil {
				return err
			}
			blob := make([]byte, 10000)
			for i := range blob {
				blob[i] = byte(i % 251)
			}
			return b.Put([]byte("blob"), blob)
		}))
		must(db.Close())
	case "read_big":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		n := 0
		ok := false
		must(db.View(func(tx *bolt.Tx) error {
			b := tx.Bucket([]byte("big"))
			if b == nil {
				return fmt.Errorf("no big")
			}
			v := b.Get([]byte("blob"))
			n = len(v)
			ok = true
			for i, c := range v {
				if c != byte(i%251) {
					ok = false
				}
			}
			return nil
		}))
		must(db.Close())
		enc, _ := json.Marshal(map[string]interface{}{"len": n, "ok": ok})
		fmt.Println(string(enc))
	case "snapshots_write_to":
		writeSnapshots(path, os.Args[3], os.Args[4], false)
	case "snapshots_copy_file":
		writeSnapshots(path, os.Args[3], os.Args[4], true)
	case "write_inline":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			root, err := tx.CreateBucket([]byte("root"))
			if err != nil {
				return err
			}
			child, err := root.CreateBucket([]byte("child"))
			if err != nil {
				return err
			}
			return child.Put([]byte("k"), []byte("v"))
		}))
		must(db.Close())
	case "write_large_freelist":
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("big"))
			if err != nil {
				return err
			}
			value := make([]byte, 4096)
			for i := 0; i < 700; i++ {
				k := fmt.Sprintf("key%06d", i)
				must(b.Put([]byte(k), value))
			}
			return nil
		}))
		must(db.Update(func(tx *bolt.Tx) error {
			return tx.DeleteBucket([]byte("big"))
		}))
		must(db.Close())
	default:
		panic("unknown mode")
	}
}

func writeSnapshots(path, oddPath, evenPath string, copyFile bool) {
	db, err := bolt.Open(path, 0600, nil)
	must(err)
	must(db.Update(func(tx *bolt.Tx) error {
		b, err := tx.CreateBucket([]byte("users"))
		if err != nil {
			return err
		}
		return b.Put([]byte("alice"), []byte("1"))
	}))
	// First commit is txid 1 (odd).
	writeSnapshot(db, oddPath, copyFile)
	must(db.Update(func(tx *bolt.Tx) error {
		return tx.Bucket([]byte("users")).Put([]byte("alice"), []byte("2"))
	}))
	// Second commit is txid 2 (even).
	writeSnapshot(db, evenPath, copyFile)
	must(db.Close())
}

func writeSnapshot(db *bolt.DB, path string, copyFile bool) {
	if copyFile {
		must(db.View(func(tx *bolt.Tx) error {
			return tx.CopyFile(path, 0600)
		}))
		return
	}
	f, err := os.Create(path)
	must(err)
	must(db.View(func(tx *bolt.Tx) error {
		_, err := tx.WriteTo(f)
		return err
	}))
	must(f.Close())
}
