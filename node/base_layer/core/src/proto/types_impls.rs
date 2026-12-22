// Copyright 2019, The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::convert::{TryFrom, TryInto};

use tari_common_types::types::{
    CompressedPublicKey,
    HashOutput,
    PrivateKey,
    UncompressedPublicKey,
};
use tari_crypto::{hashing::DomainSeparation, signatures::CompressedSchnorrSignature};
use tari_utilities::{ByteArray, ByteArrayError};

use super::types as proto;

//---------------------------------- Signature --------------------------------------------//

impl<H: DomainSeparation> TryFrom<proto::Signature>
    for CompressedSchnorrSignature<UncompressedPublicKey, PrivateKey, H>
{
    type Error = String;

    fn try_from(sig: proto::Signature) -> Result<Self, Self::Error> {
        let public_nonce = CompressedPublicKey::from_canonical_bytes(&sig.public_nonce).map_err(|e| e.to_string())?;
        let signature = PrivateKey::from_canonical_bytes(&sig.signature).map_err(|e| e.to_string())?;

        Ok(Self::new(public_nonce, signature))
    }
}

impl<H: DomainSeparation> From<&CompressedSchnorrSignature<UncompressedPublicKey, PrivateKey, H>> for proto::Signature {
    fn from(sig: &CompressedSchnorrSignature<UncompressedPublicKey, PrivateKey, H>) -> Self {
        Self {
            public_nonce: sig.get_compressed_public_nonce().to_vec(),
            signature: sig.get_signature().to_vec(),
        }
    }
}

impl<H: DomainSeparation> From<CompressedSchnorrSignature<UncompressedPublicKey, PrivateKey, H>> for proto::Signature {
    fn from(sig: CompressedSchnorrSignature<UncompressedPublicKey, PrivateKey, H>) -> Self {
        (&sig).into()
    }
}

//---------------------------------- HashOutput --------------------------------------------//

impl TryFrom<proto::HashOutput> for HashOutput {
    type Error = String;

    fn try_from(output: proto::HashOutput) -> Result<Self, Self::Error> {
        output
            .data
            .try_into()
            .map_err(|_| "Invalid transaction hash".to_string())
    }
}

impl From<HashOutput> for proto::HashOutput {
    fn from(output: HashOutput) -> Self {
        Self { data: output.to_vec() }
    }
}

//--------------------------------- PrivateKey -----------------------------------------//

impl TryFrom<proto::PrivateKey> for PrivateKey {
    type Error = ByteArrayError;

    fn try_from(offset: proto::PrivateKey) -> Result<Self, Self::Error> {
        PrivateKey::from_canonical_bytes(&offset.data)
    }
}

impl From<PrivateKey> for proto::PrivateKey {
    fn from(offset: PrivateKey) -> Self {
        Self { data: offset.to_vec() }
    }
}
