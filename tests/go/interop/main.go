package main

import (
	"encoding/hex"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	bolt "go.etcd.io/bbolt"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}

type diffOp struct {
	Kind     string   `json:"kind"`
	Path     []string `json:"path"`
	Key      string   `json:"key"`
	Value    string   `json:"value"`
	Sequence uint64   `json:"sequence"`
}

type snapshotBucket struct {
	Name     string           `json:"name"`
	Sequence uint64           `json:"sequence"`
	Values   [][2]string      `json:"values"`
	Buckets  []snapshotBucket `json:"buckets"`
}

type snapshotRoot struct {
	Buckets []snapshotBucket `json:"buckets"`
}

func decodePath(path []string) ([][]byte, error) {
	out := make([][]byte, len(path))
	for i, name := range path {
		v, err := hex.DecodeString(name)
		if err != nil {
			return nil, err
		}
		out[i] = v
	}
	return out, nil
}

func bucketAt(tx *bolt.Tx, path [][]byte, create bool) (*bolt.Bucket, error) {
	if len(path) == 0 {
		return nil, fmt.Errorf("empty bucket path")
	}
	var b *bolt.Bucket
	for i, name := range path {
		if i == 0 {
			if create {
				var err error
				b, err = tx.CreateBucketIfNotExists(name)
				if err != nil {
					return nil, err
				}
			} else {
				b = tx.Bucket(name)
			}
		} else if create {
			var err error
			b, err = b.CreateBucketIfNotExists(name)
			if err != nil {
				return nil, err
			}
		} else {
			b = b.Bucket(name)
		}
		if b == nil {
			return nil, fmt.Errorf("bucket missing at segment %d", i)
		}
	}
	return b, nil
}

func applyDiffOp(db *bolt.DB, op diffOp) error {
	path, err := decodePath(op.Path)
	if err != nil {
		return err
	}
	return db.Update(func(tx *bolt.Tx) error {
		switch op.Kind {
		case "create":
			_, err := bucketAt(tx, path, true)
			return err
		case "put":
			b, err := bucketAt(tx, path, false)
			if err != nil {
				return err
			}
			key, err := hex.DecodeString(op.Key)
			if err != nil {
				return err
			}
			value, err := hex.DecodeString(op.Value)
			if err != nil {
				return err
			}
			return b.Put(key, value)
		case "delete":
			b, err := bucketAt(tx, path, false)
			if err != nil {
				return err
			}
			key, err := hex.DecodeString(op.Key)
			if err != nil {
				return err
			}
			return b.Delete(key)
		case "delete_bucket":
			if len(path) == 0 {
				return fmt.Errorf("empty delete_bucket path")
			}
			if len(path) == 1 {
				return tx.DeleteBucket(path[0])
			}
			parent, err := bucketAt(tx, path[:len(path)-1], false)
			if err != nil {
				return err
			}
			return parent.DeleteBucket(path[len(path)-1])
		case "set_sequence":
			b, err := bucketAt(tx, path, false)
			if err != nil {
				return err
			}
			return b.SetSequence(op.Sequence)
		default:
			return fmt.Errorf("unknown diff op %q", op.Kind)
		}
	})
}

func dumpBucket(name []byte, b *bolt.Bucket) (snapshotBucket, error) {
	out := snapshotBucket{
		Name:     hex.EncodeToString(name),
		Sequence: b.Sequence(),
		Values:   make([][2]string, 0),
		Buckets:  make([]snapshotBucket, 0),
	}
	err := b.ForEach(func(k, v []byte) error {
		if v != nil {
			out.Values = append(out.Values, [2]string{hex.EncodeToString(k), hex.EncodeToString(v)})
			return nil
		}
		child := b.Bucket(k)
		if child == nil {
			return fmt.Errorf("missing child bucket %x", k)
		}
		dumped, err := dumpBucket(k, child)
		if err != nil {
			return err
		}
		out.Buckets = append(out.Buckets, dumped)
		return nil
	})
	return out, err
}

func dumpSnapshot(db *bolt.DB) (snapshotRoot, error) {
	out := snapshotRoot{Buckets: make([]snapshotBucket, 0)}
	err := db.View(func(tx *bolt.Tx) error {
		return tx.ForEach(func(name []byte, b *bolt.Bucket) error {
			dumped, err := dumpBucket(name, b)
			if err != nil {
				return err
			}
			out.Buckets = append(out.Buckets, dumped)
			return nil
		})
	})
	return out, err
}

type bucketStatsJSON struct {
	BranchPageN       int `json:"branch_page_n"`
	BranchOverflowN   int `json:"branch_overflow_n"`
	LeafPageN         int `json:"leaf_page_n"`
	LeafOverflowN     int `json:"leaf_overflow_n"`
	KeyN              int `json:"key_n"`
	Depth             int `json:"depth"`
	BranchAlloc       int `json:"branch_alloc"`
	BranchInuse       int `json:"branch_inuse"`
	LeafAlloc         int `json:"leaf_alloc"`
	LeafInuse         int `json:"leaf_inuse"`
	BucketN           int `json:"bucket_n"`
	InlineBucketN     int `json:"inline_bucket_n"`
	InlineBucketInuse int `json:"inline_bucket_inuse"`
}

func toStatsJSON(s bolt.BucketStats) bucketStatsJSON {
	return bucketStatsJSON{
		BranchPageN:       s.BranchPageN,
		BranchOverflowN:   s.BranchOverflowN,
		LeafPageN:         s.LeafPageN,
		LeafOverflowN:     s.LeafOverflowN,
		KeyN:              s.KeyN,
		Depth:             s.Depth,
		BranchAlloc:       s.BranchAlloc,
		BranchInuse:       s.BranchInuse,
		LeafAlloc:         s.LeafAlloc,
		LeafInuse:         s.LeafInuse,
		BucketN:           s.BucketN,
		InlineBucketN:     s.InlineBucketN,
		InlineBucketInuse: s.InlineBucketInuse,
	}
}

func collectBucketStats(prefix string, b *bolt.Bucket, out map[string]bucketStatsJSON) error {
	out[prefix] = toStatsJSON(b.Stats())
	return b.ForEachBucket(func(name []byte) error {
		child := b.Bucket(name)
		if child == nil {
			return fmt.Errorf("missing child bucket %q under %q", name, prefix)
		}
		next := string(name)
		if prefix != "" {
			next = prefix + "/" + next
		}
		return collectBucketStats(next, child, out)
	})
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
	case "quick-inputs":
		must(json.NewEncoder(os.Stdout).Encode(quickInputs()))
	case "open-case":
		openCase(path, os.Args[3])
	case "lifecycle", "callback":
		size, err := strconv.Atoi(os.Args[4])
		must(err)
		if mode == "callback" {
			callbackCase(path, os.Args[3], size)
		} else {
			lifecycle(path, os.Args[3], size)
		}
	case "simulate":
		simulate(path, os.Args[3:])
	case "replay":
		runReplay(path, os.Args[3])
	case "log":
		runLogMode(path)
	case "diff":
		raw, err := os.ReadFile(os.Args[3])
		must(err)
		var ops []diffOp
		must(json.Unmarshal(raw, &ops))
		db, err := bolt.Open(path, 0600, &bolt.Options{NoSync: true})
		must(err)
		for i, op := range ops {
			if err := applyDiffOp(db, op); err != nil {
				panic(fmt.Sprintf("op %d %+v: %v", i, op, err))
			}
			snap, err := dumpSnapshot(db)
			must(err)
			line, err := json.Marshal(snap)
			must(err)
			fmt.Println(string(line))
		}
		must(db.Close())
	case "check":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		must(db.View(func(tx *bolt.Tx) error {
			for err := range tx.Check() {
				return err
			}
			return nil
		}))
		must(db.Close())
		fmt.Println(`{"ok":true}`)
	case "check_messages":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true, PreLoadFreelist: true})
		must(err)
		messages := make([]string, 0)
		must(db.View(func(tx *bolt.Tx) error {
			for err := range tx.Check() {
				messages = append(messages, err.Error())
			}
			return nil
		}))
		must(db.Close())
		enc, err := json.Marshal(messages)
		must(err)
		fmt.Println(string(enc))
	case "write_fill_percent":
		fill, err := strconv.ParseFloat(os.Args[3], 64)
		must(err)
		pageSize := 1024
		if len(os.Args) > 4 {
			pageSize, err = strconv.Atoi(os.Args[4])
			must(err)
		}
		db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: pageSize})
		must(err)
		value := []byte(strings.Repeat("v", 64))
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("b"))
			if err != nil {
				return err
			}
			b.FillPercent = fill
			for i := 0; i < 600; i++ {
				key := fmt.Sprintf("k%04d", i)
				if err := b.Put([]byte(key), value); err != nil {
					return err
				}
			}
			return nil
		}))
		must(db.Close())
	case "delete_fill_percent":
		fill, err := strconv.ParseFloat(os.Args[3], 64)
		must(err)
		count, err := strconv.Atoi(os.Args[4])
		must(err)
		db, err := bolt.Open(path, 0600, nil)
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b := tx.Bucket([]byte("b"))
			b.FillPercent = fill
			for i := 0; i < count; i++ {
				if err := b.Delete([]byte(fmt.Sprintf("k%04d", i))); err != nil {
					return err
				}
			}
			return nil
		}))
		must(db.Close())
	case "dump":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		snap, err := dumpSnapshot(db)
		must(err)
		must(db.Close())
		enc, err := json.Marshal(snap)
		must(err)
		fmt.Println(string(enc))
	case "stats":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		out := map[string]bucketStatsJSON{}
		must(db.View(func(tx *bolt.Tx) error {
			return tx.ForEach(func(name []byte, b *bolt.Bucket) error {
				return collectBucketStats(string(name), b, out)
			})
		}))
		must(db.Close())
		enc, _ := json.Marshal(out)
		fmt.Println(string(enc))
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
	case "try_lock":
		db, err := bolt.Open(path, 0600, &bolt.Options{Timeout: 50 * time.Millisecond})
		if err == bolt.ErrTimeout {
			fmt.Println("Timeout")
			return
		}
		must(err)
		must(db.Close())
		fmt.Println("OK")
	case "surviving_meta":
		db, err := bolt.Open(path, 0600, &bolt.Options{ReadOnly: true})
		must(err)
		must(db.View(func(tx *bolt.Tx) error {
			return json.NewEncoder(os.Stdout).Encode([]any{tx.ID(), string(tx.Bucket([]byte("users")).Get([]byte("alice")))})
		}))
		must(db.Close())
	case "init_write_error":
		initWriteError(path)
	case "metadata_mutations":
		metadataMutations(path)
	case "seeded":
		seededReplay(path)
	case "snapshot_inventory":
		snapshotInventory(path)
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
	case "write_hashmap_freelist":
		db, err := bolt.Open(path, 0600, &bolt.Options{FreelistType: bolt.FreelistMapType})
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("users"))
			if err != nil {
				return err
			}
			return b.Put([]byte("alice"), []byte("1"))
		}))
		must(db.Close())
	case "write_no_freelist_sync":
		db, err := bolt.Open(path, 0600, &bolt.Options{NoFreelistSync: true})
		must(err)
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucket([]byte("users"))
			if err != nil {
				return err
			}
			return b.Put([]byte("alice"), []byte("1"))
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

func runLogMode(path string) {
	lg := &bolt.DefaultLogger{Logger: log.New(os.Stdout, "LOG ", 0)}
	lg.EnableDebug()
	logOptions := func(timeout time.Duration) *bolt.Options {
		return &bolt.Options{
			Logger:       lg,
			Timeout:      timeout,
			FreelistType: bolt.FreelistArrayType,
			PageSize:     os.Getpagesize(),
		}
	}

	db, err := bolt.Open(path, 0666, logOptions(0))
	must(err)
	tx, err := db.Begin(true)
	must(err)
	b, err := tx.CreateBucket([]byte("widgets"))
	must(err)
	must(b.Put([]byte("foo"), []byte("bar")))
	must(b.Delete([]byte("foo")))
	must(tx.Commit())
	must(db.Sync())
	must(db.Close())

	missing := filepath.Join(filepath.Dir(path), "missing-dir", filepath.Base(path))
	_, _ = bolt.Open(missing, 0666, logOptions(0))

	holder, err := bolt.Open(path, 0666, nil)
	must(err)
	_, _ = bolt.Open(path, 0666, logOptions(50*time.Millisecond))
	must(holder.Close())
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

// Snapshot the quiescent source too so both engines export the same page IDs.
func snapshotInventory(dir string) {
	path := filepath.Join(dir, "source.db")
	db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: 4096})
	must(err)
	for i := 0; i < 2; i++ {
		must(db.Update(func(tx *bolt.Tx) error {
			b, err := tx.CreateBucketIfNotExists([]byte("users"))
			if err != nil {
				return err
			}
			return b.Put([]byte("alice"), []byte(strconv.Itoa(i)))
		}))
		prefix := filepath.Join(dir, strconv.Itoa(i))
		data, err := os.ReadFile(path)
		must(err)
		must(os.WriteFile(prefix+".db", data, 0600))
		writeSnapshot(db, prefix+".go.write", false)
		writeSnapshot(db, prefix+".go.copy", true)
	}
	must(db.Close())
}
