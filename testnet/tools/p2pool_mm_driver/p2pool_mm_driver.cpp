// Story 19.12 (D-834, F10), deliverable B: the merge-mining TAG and the AUX PROOF of one P2Pool template, built by P2Pool's OWN code.
// [CANDIDATE]; nothing here clears I-9. This file holds no tag layout and no tree rule of its own: it calls, from the pinned P2Pool source
// (toolchain/pins.env P2POOL_*; fetched by testnet/scripts/fetch_p2pool.sh):
//   * p2pool::find_aux_nonce       the nonce that gives every chain its own slot (src/merkle.cpp),
//   * p2pool::get_aux_slot         the slot of a chain id under that nonce,
//   * p2pool::merkle_hash_full_tree, p2pool::get_merkle_proof, p2pool::get_root_from_proof   the tree, the proof, the root,
//   * p2pool::PoolBlock::encode_merkle_tree_data   the number the tag carries (src/pool_block.h),
// and writes the extra field exactly as P2Pool's BlockTemplate::create_miner_tx does (src/block_template.cpp): TX_EXTRA_MERGE_MINING_TAG (0x03),
// one size byte = (bytes of the varint) + 32, the varint of the tree data, the 32-byte root. Only the four bytes-in-hex arguments are this file's.
//
//   p2pool_mm_driver <consensus-id-hex> <sidechain-id-hex> <aux-chain-id-hex> <aux-hash-hex>
// The consensus id and the sidechain id are P2Pool's side chain's (its slot is the second leaf of every tree here); the aux chain is AGC (its chain id
// and its merge-mining hash). Output: `key=value` lines (nonce, slot, n_chains, tree_data, tag, root, proof, path), the tag as hex.
#include "common.h"
#include "keccak.h"
#include "merkle.h"
#include "pool_block.h"

#include <cctype>
#include <cstdio>
#include <string>

using namespace p2pool;

static bool parse_hash(const char* s, hash& out)
{
	if (strlen(s) != 2 * HASH_SIZE) return false;
	for (size_t i = 0; i < 2 * HASH_SIZE; ++i) {
		if (!isxdigit(static_cast<unsigned char>(s[i]))) return false;   // sscanf("%2x") would take a sign, a space or "0x" and stop short
	}
	for (size_t i = 0; i < HASH_SIZE; ++i) {
		unsigned v;
		if (sscanf(s + 2 * i, "%2x", &v) != 1) return false;
		out.h[i] = static_cast<uint8_t>(v);
	}
	return true;
}

static std::string hex(const uint8_t* p, size_t n)
{
	std::string r;
	char b[3];
	for (size_t i = 0; i < n; ++i) { snprintf(b, sizeof(b), "%02x", p[i]); r += b; }
	return r;
}

int main(int argc, char** argv)
{
	hash consensus, sidechain, aux_id, aux_hash;
	if (argc != 5 || !parse_hash(argv[1], consensus) || !parse_hash(argv[2], sidechain) || !parse_hash(argv[3], aux_id) || !parse_hash(argv[4], aux_hash)) {
		fprintf(stderr, "usage: p2pool_mm_driver <consensus-id> <sidechain-id> <aux-chain-id> <aux-hash>   (each 64 hex characters)\n");
		return 64;
	}

	// P2Pool's update_aux_data: the aux chains' ids, then the side chain's consensus id; the nonce is found over all of them.
	std::vector<hash> ids{ aux_id, consensus };
	uint32_t nonce = 0;
	if (!find_aux_nonce(ids, nonce)) { fprintf(stderr, "no aux nonce\n"); return 1; }
	const uint32_t n = static_cast<uint32_t>(ids.size());

	// BlockTemplate::get_aux_proof: every leaf at its slot, the side chain's own leaf its sidechain id; the proof is for the aux chain's hash.
	std::vector<hash> leaves(n);
	const uint32_t aux_slot = get_aux_slot(aux_id, nonce, n);
	const uint32_t sc_slot = get_aux_slot(consensus, nonce, n);
	leaves[aux_slot] = aux_hash;
	leaves[sc_slot] = sidechain;
	std::vector<std::vector<hash>> tree;
	merkle_hash_full_tree(leaves, tree);
	std::vector<hash> proof;
	uint32_t path = 0;
	if (!get_merkle_proof(tree, aux_hash, proof, path)) { fprintf(stderr, "no proof\n"); return 1; }
	const root_hash root = get_root_from_proof(aux_hash, proof, aux_slot, n);
	if (!verify_merkle_proof(aux_hash, proof, path, root)) { fprintf(stderr, "P2Pool's own verifier refuses its own proof\n"); return 1; }

	// BlockTemplate::create_miner_tx: TX_EXTRA_MERGE_MINING_TAG, size byte, varint(merkle tree data), 32-byte root.
	const uint64_t tree_data = PoolBlock::encode_merkle_tree_data(n, nonce);
	std::vector<uint8_t> varint;
	writeVarint(tree_data, varint);
	std::vector<uint8_t> tag;
	tag.push_back(TX_EXTRA_MERGE_MINING_TAG);
	tag.push_back(static_cast<uint8_t>(varint.size() + HASH_SIZE));
	tag.insert(tag.end(), varint.begin(), varint.end());
	tag.insert(tag.end(), root.h, root.h + HASH_SIZE);

	printf("nonce=%u\nslot=%u\nn_chains=%u\ntree_data=%llu\npath=%u\nroot=%s\ntag=%s\n", nonce, aux_slot, n, static_cast<unsigned long long>(tree_data), path, hex(root.h, HASH_SIZE).c_str(), hex(tag.data(), tag.size()).c_str());
	for (const hash& h : proof) printf("proof=%s\n", hex(h.h, HASH_SIZE).c_str());
	return 0;
}
