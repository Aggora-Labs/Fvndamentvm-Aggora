// Story 19.12: P2Pool v4.18 includes BoringSSL's <openssl/sha2.h> for SHA256(); OpenSSL has the same function in <openssl/sha.h>. SHA-256 is a standard function, not P2Pool's rule.
#include <openssl/sha.h>
