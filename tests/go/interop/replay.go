package main

import (
	"bufio"
	"bytes"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"strings"

	bolt "go.etcd.io/bbolt"
)

type replayHeader struct {
	PageSize  int    `json:"page_size"`
	ValueSize int    `json:"value_size"`
	Seed      uint64 `json:"seed"`
}

type replayOp struct {
	Kind   string   `json:"kind"`
	Path   []string `json:"path"`
	Key    string   `json:"key"`
	Value  string   `json:"value"`
	Child  string   `json:"child"`
	Source []string `json:"source"`
	Dest   []string `json:"dest"`
}

func replayErrorClass(err error) string {
	if err == nil {
		return ""
	}
	lower := strings.ToLower(err.Error())
	switch {
	case strings.Contains(lower, "bucket not found"):
		return "BucketNotFound"
	case strings.Contains(lower, "bucket already exists"):
		return "BucketExists"
	case strings.Contains(lower, "incompatible value"):
		return "IncompatibleValue"
	case strings.Contains(lower, "bucket name required"):
		return "BucketNameRequired"
	case strings.Contains(lower, "key too large"):
		return "KeyTooLarge"
	case strings.Contains(lower, "key required"):
		return "KeyRequired"
	case strings.Contains(lower, "tx not writable"):
		return "TxNotWritable"
	case strings.Contains(lower, "tx closed"):
		return "TxClosed"
	case strings.Contains(lower, "same bucket"):
		return "SameBuckets"
	case strings.Contains(lower, "different database"):
		return "DifferentDB"
	case strings.Contains(lower, "read-only"):
		return "DatabaseReadOnly"
	default:
		return "Invalid"
	}
}

func replayErrOutcome(err error) map[string]interface{} {
	return map[string]interface{}{"status": "error", "class": replayErrorClass(err)}
}

func replayResolveBucket(tx *bolt.Tx, path []string) (*bolt.Bucket, error) {
	decoded, err := decodePath(path)
	if err != nil {
		return nil, err
	}
	if len(decoded) == 0 {
		return nil, fmt.Errorf("bucket not found")
	}
	b := tx.Bucket(decoded[0])
	if b == nil {
		return nil, fmt.Errorf("bucket not found")
	}
	for _, name := range decoded[1:] {
		b = b.Bucket(name)
		if b == nil {
			return nil, fmt.Errorf("bucket not found")
		}
	}
	return b, nil
}

func replayCreateBucket(tx *bolt.Tx, path []string, ifNotExists bool) error {
	decoded, err := decodePath(path)
	if err != nil {
		return err
	}
	if len(decoded) == 0 {
		return fmt.Errorf("bucket name required")
	}
	if len(decoded) == 1 {
		if ifNotExists {
			_, err = tx.CreateBucketIfNotExists(decoded[0])
		} else {
			_, err = tx.CreateBucket(decoded[0])
		}
		return err
	}
	b := tx.Bucket(decoded[0])
	if b == nil {
		return fmt.Errorf("bucket not found")
	}
	for i, name := range decoded[1:] {
		if i+1 == len(decoded)-1 {
			if ifNotExists {
				_, err = b.CreateBucketIfNotExists(name)
			} else {
				_, err = b.CreateBucket(name)
			}
			return err
		}
		b = b.Bucket(name)
		if b == nil {
			return fmt.Errorf("bucket not found")
		}
	}
	return nil
}

func replayDeleteBucket(tx *bolt.Tx, path []string) error {
	decoded, err := decodePath(path)
	if err != nil {
		return err
	}
	if len(decoded) == 0 {
		return fmt.Errorf("bucket not found")
	}
	if len(decoded) == 1 {
		return tx.DeleteBucket(decoded[0])
	}
	parent, err := replayResolveBucket(tx, path[:len(path)-1])
	if err != nil {
		return err
	}
	return parent.DeleteBucket(decoded[len(decoded)-1])
}

func replayCursorOutcome(bytesKey, value []byte, found bool) map[string]interface{} {
	if !found {
		return map[string]interface{}{"status": "ok", "key": nil, "value": nil}
	}
	var valueField interface{}
	if value != nil {
		valueField = hex.EncodeToString(value)
	}
	return map[string]interface{}{
		"status": "ok",
		"key":    hex.EncodeToString(bytesKey),
		"value":  valueField,
	}
}

func replayReadOrView(db *bolt.DB, tx *bolt.Tx, fn func(*bolt.Tx) (map[string]interface{}, error)) map[string]interface{} {
	if tx != nil {
		out, err := fn(tx)
		if err != nil {
			return replayErrOutcome(err)
		}
		return out
	}
	var out map[string]interface{}
	err := db.View(func(rtx *bolt.Tx) error {
		var err error
		out, err = fn(rtx)
		return err
	})
	if err != nil {
		return replayErrOutcome(err)
	}
	return out
}

func runReplay(path, opsPath string) {
	raw, err := os.ReadFile(opsPath)
	must(err)
	scanner := bufio.NewScanner(bytes.NewReader(raw))
	scanner.Buffer(make([]byte, 1024*1024), 8*1024*1024)
	if !scanner.Scan() {
		panic("replay protocol missing header")
	}
	var header replayHeader
	must(json.Unmarshal(scanner.Bytes(), &header))
	db, err := bolt.Open(path, 0600, &bolt.Options{PageSize: header.PageSize, NoSync: true})
	must(err)
	defer func() { must(db.Close()) }()

	var tx *bolt.Tx
	cursors := map[string][]byte{}
	closeTx := func(commit bool) error {
		if tx == nil {
			return fmt.Errorf("tx closed")
		}
		var err error
		if commit {
			err = tx.Commit()
		} else {
			err = tx.Rollback()
		}
		tx = nil
		cursors = map[string][]byte{}
		return err
	}
	pathKey := func(path []string) string { return strings.Join(path, "/") }
	emitSnapshot := func(step int) {
		snap, err := dumpSnapshot(db)
		must(err)
		line, err := json.Marshal(map[string]interface{}{
			"step": step, "kind": "snapshot", "outcome": snap,
		})
		must(err)
		fmt.Println(string(line))
	}

	step := 0
	for scanner.Scan() {
		var op replayOp
		must(json.Unmarshal(scanner.Bytes(), &op))
		committed := false
		var outcome map[string]interface{}
		switch op.Kind {
		case "managed_put":
			if tx != nil {
				panic("managed update during write")
			}
			key, err := hex.DecodeString(op.Key)
			must(err)
			value, err := hex.DecodeString(op.Value)
			must(err)
			err = db.Update(func(w *bolt.Tx) error {
				if err := replayCreateBucket(w, op.Path, true); err != nil {
					return err
				}
				b, err := replayResolveBucket(w, op.Path)
				if err != nil {
					return err
				}
				return b.Put(key, value)
			})
			if err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
				committed = true
			}
		case "copy_snapshot":
			dest := path + ".copy"
			must(db.View(func(read *bolt.Tx) error { return read.CopyFile(dest, 0600) }))
			copied, err := bolt.Open(dest, 0600, &bolt.Options{ReadOnly: true})
			must(err)
			snap, err := dumpSnapshot(copied)
			must(err)
			must(copied.Close())
			outcome = map[string]interface{}{"snapshot": snap}
		case "begin_write":
			if tx != nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if tx, err = db.Begin(true); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				cursors = map[string][]byte{}
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "commit":
			if err := closeTx(true); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				committed = true
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "rollback":
			if err := closeTx(false); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "create_bucket", "create_bucket_if_not_exists":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if err := replayCreateBucket(tx, op.Path, op.Kind == "create_bucket_if_not_exists"); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "delete_bucket":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if err := replayDeleteBucket(tx, op.Path); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "move_bucket":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else {
				child, derr := hex.DecodeString(op.Child)
				var src, dst *bolt.Bucket
				if derr == nil && len(op.Source) > 0 {
					src, derr = replayResolveBucket(tx, op.Source)
				}
				if derr == nil && len(op.Dest) > 0 {
					dst, derr = replayResolveBucket(tx, op.Dest)
				}
				if derr == nil {
					derr = tx.MoveBucket(child, src, dst)
				}
				if derr != nil {
					outcome = replayErrOutcome(derr)
				} else {
					outcome = map[string]interface{}{"status": "ok"}
				}
			}
		case "put":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if b, err := replayResolveBucket(tx, op.Path); err != nil {
				outcome = replayErrOutcome(err)
			} else if key, err := hex.DecodeString(op.Key); err != nil {
				outcome = replayErrOutcome(err)
			} else if value, err := hex.DecodeString(op.Value); err != nil {
				outcome = replayErrOutcome(err)
			} else if err := b.Put(key, value); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "delete":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if b, err := replayResolveBucket(tx, op.Path); err != nil {
				outcome = replayErrOutcome(err)
			} else if key, err := hex.DecodeString(op.Key); err != nil {
				outcome = replayErrOutcome(err)
			} else if err := b.Delete(key); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "get":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				key, err := hex.DecodeString(op.Key)
				if err != nil {
					return nil, err
				}
				value := b.Get(key)
				if value == nil {
					return map[string]interface{}{"status": "ok", "value": nil}, nil
				}
				return map[string]interface{}{"status": "ok", "value": hex.EncodeToString(value)}, nil
			})
		case "seek":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				key, err := hex.DecodeString(op.Key)
				if err != nil {
					return nil, err
				}
				c := b.Cursor()
				k, v := c.Seek(key)
				if k != nil {
					cursors[pathKey(op.Path)] = append([]byte(nil), k...)
				}
				return replayCursorOutcome(k, v, k != nil), nil
			})
		case "first", "last":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				c := b.Cursor()
				var k, v []byte
				if op.Kind == "first" {
					k, v = c.First()
				} else {
					k, v = c.Last()
				}
				if k != nil {
					cursors[pathKey(op.Path)] = append([]byte(nil), k...)
				}
				return replayCursorOutcome(k, v, k != nil), nil
			})
		case "next":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				last, ok := cursors[pathKey(op.Path)]
				if !ok {
					return map[string]interface{}{"status": "error", "class": "IncompatibleValue"}, nil
				}
				c := b.Cursor()
				k, v := c.Seek(last)
				if k == nil {
					return replayCursorOutcome(nil, nil, false), nil
				}
				if bytes.Equal(k, last) {
					k, v = c.Next()
				}
				if k != nil {
					cursors[pathKey(op.Path)] = append([]byte(nil), k...)
				}
				return replayCursorOutcome(k, v, k != nil), nil
			})
		case "prev":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				last, ok := cursors[pathKey(op.Path)]
				if !ok {
					return map[string]interface{}{"status": "error", "class": "IncompatibleValue"}, nil
				}
				c := b.Cursor()
				k, v := c.Seek(last)
				if k == nil {
					k, v = c.Last()
				} else {
					k, v = c.Prev()
				}
				if k != nil {
					cursors[pathKey(op.Path)] = append([]byte(nil), k...)
				}
				return replayCursorOutcome(k, v, k != nil), nil
			})
		case "cursor_delete":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if last, ok := cursors[pathKey(op.Path)]; !ok {
				outcome = map[string]interface{}{"status": "error", "class": "IncompatibleValue"}
			} else if b, err := replayResolveBucket(tx, op.Path); err != nil {
				outcome = replayErrOutcome(err)
			} else if err := b.Delete(last); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok"}
			}
		case "for_each":
			outcome = replayReadOrView(db, tx, func(rtx *bolt.Tx) (map[string]interface{}, error) {
				b, err := replayResolveBucket(rtx, op.Path)
				if err != nil {
					return nil, err
				}
				entries := make([][2]interface{}, 0)
				err = b.ForEach(func(k, v []byte) error {
					var value interface{}
					if v != nil {
						value = hex.EncodeToString(v)
					}
					entries = append(entries, [2]interface{}{hex.EncodeToString(k), value})
					return nil
				})
				if err != nil {
					return nil, err
				}
				return map[string]interface{}{"status": "ok", "entries": entries}, nil
			})
		case "next_sequence":
			if tx == nil {
				outcome = replayErrOutcome(fmt.Errorf("tx closed"))
			} else if b, err := replayResolveBucket(tx, op.Path); err != nil {
				outcome = replayErrOutcome(err)
			} else if seq, err := b.NextSequence(); err != nil {
				outcome = replayErrOutcome(err)
			} else {
				outcome = map[string]interface{}{"status": "ok", "value": seq}
			}
		default:
			outcome = map[string]interface{}{"status": "error", "class": "Invalid"}
		}
		line, err := json.Marshal(map[string]interface{}{
			"step": step, "kind": op.Kind, "outcome": outcome,
		})
		must(err)
		fmt.Println(string(line))
		if committed {
			emitSnapshot(step)
		}
		step++
	}
	must(scanner.Err())
}
