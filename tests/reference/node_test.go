// Run inside the pinned package with go test -overlay.
package bbolt

import (
	"encoding/json"
	"fmt"
	"os"
	"testing"

	"go.etcd.io/bbolt/internal/common"
)

func TestBoltNodeObservations(t *testing.T) {
	newNode := func(leaf bool) *node {
		m := &common.Meta{}
		m.SetPgid(1)
		return &node{isLeaf: leaf, bucket: &Bucket{tx: &Tx{db: &DB{}, meta: m}}}
	}
	records := func(n *node) []any {
		var rows []any
		for _, i := range n.inodes {
			rows = append(rows, []any{string(i.Key()), string(i.Value()), i.Flags()})
		}
		return rows
	}
	split := func(count int, size uintptr) any {
		n := newNode(false)
		for i := 1; i <= count; i++ {
			key := []byte(fmt.Sprintf("%08d", i))
			n.put(key, key, []byte("0123456701234567"), 0, 0)
		}
		parts := n.split(size)
		if n.parent != nil {
			parts = n.parent.children
		}
		var groups []any
		for _, part := range parts {
			groups = append(groups, records(part))
		}
		return map[string]any{"parent": n.parent != nil, "groups": groups}
	}
	n := newNode(false)
	for _, pair := range [][2]string{{"baz", "2"}, {"foo", "0"}, {"bar", "1"}} {
		key := []byte(pair[0])
		n.put(key, key, []byte(pair[1]), 0, 0)
	}
	n.put([]byte("foo"), []byte("foo"), []byte("3"), 0, common.LeafPageFlag)
	var input, output [4096]byte
	p := common.LoadPage(input[:])
	p.SetFlags(common.LeafPageFlag)
	p.SetCount(2)
	elems := p.LeafPageElements()
	elems[0] = *common.NewLeafPageElement(0, 32, 3, 4)
	elems[1] = *common.NewLeafPageElement(0, 23, 10, 3)
	copy(input[48:], "barfoozhelloworldbye")
	read := &node{}
	read.read(p)
	leaf := newNode(true)
	for _, pair := range [][2]string{{"susy", "que"}, {"ricki", "lake"}, {"john", "johnson"}} {
		key := []byte(pair[0])
		leaf.put(key, key, []byte(pair[1]), 0, 0)
	}
	p = common.LoadPage(output[:])
	leaf.write(p)
	decoded := &node{}
	decoded.read(p)
	data, err := json.Marshal(map[string]any{
		"TestNode_put":              records(n),
		"TestNode_read_LeafPage":    map[string]any{"leaf": read.isLeaf, "records": records(read)},
		"TestNode_write_LeafPage":   map[string]any{"leaf": decoded.isLeaf, "records": records(decoded), "page": output},
		"TestNode_split":            split(5, 100),
		"TestNode_split_MinKeys":    split(2, 20),
		"TestNode_split_SinglePage": split(5, 4096),
	})
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(os.Getenv("BOLTDB_NODE_OUTPUT"), data, 0600); err != nil {
		t.Fatal(err)
	}
}
