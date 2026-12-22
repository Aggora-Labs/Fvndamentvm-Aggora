package payment

import "github.com/consensys/gnark/frontend"

// The two hash roles of the k tree (Story 17.26; REGISTRY.md section 8), on the sponge of hash.go, each with its own domain tag first (H-1).
// They are in their own file so that no line of the running circuit moves, and the tags are CONSTANTS, not package variables, so that
// nothing here runs in a binary that does not look k up.

const (
	tagKLeafHex = "4147432f76312f6b2d6c656166" // "AGC/v1/k-leaf"
	tagKNodeHex = "4147432f76312f6b2d6e6f6465" // "AGC/v1/k-node"
)

func hashKLeaf(a frontend.API, age, k frontend.Variable) frontend.Variable {
	return sponge(a, hexInt(tagKLeafHex), age, k)
}

func hashKNode(a frontend.API, left, right frontend.Variable) frontend.Variable {
	return sponge(a, hexInt(tagKNodeHex), left, right)
}
