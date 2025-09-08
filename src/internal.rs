use std::{collections::HashMap, ops::Deref};

use alloy_eips::BlockId;
use alloy_primitives::{Address, U256};
use alloy_provider::{Network, Provider};

use alloy_primitives::FixedBytes;
use alloy_primitives::TxKind;
use alloy_rpc_types::TransactionInput;
use alloy_rpc_types::TransactionRequest;
use alloy_sol_macro::sol;
use alloy_sol_types::SolCall;

const CONFIG_STORE_SLOT: u32 = 3;
const POOL_CONFIG_STORE_ENTRY_SIZE: usize = 32;

#[derive(Debug, Default, Clone)]
pub struct AngstromPoolConfigStore {
    entries: HashMap<AngstromPoolPartialKey, AngPoolConfigEntry>,
}

impl AngstromPoolConfigStore {
    pub async fn load_from_chain<N, P>(
        angstrom_contract: Address,
        block_id: BlockId,
        provider: &P,
    ) -> eyre::Result<AngstromPoolConfigStore>
    where
        N: Network,
        P: Provider<N>,
    {
        // offset of 6 bytes
        let value = provider
            .get_storage_at(angstrom_contract, U256::from(CONFIG_STORE_SLOT))
            .block_id(block_id)
            .await
            .map_err(|e| eyre::eyre!("Error getting storage: {e}"))?;

        let value_bytes: [u8; 32] = value.to_be_bytes();
        let config_store_address =
            Address::from(<[u8; 20]>::try_from(&value_bytes[4..24]).unwrap());

        let code = provider
            .get_code_at(config_store_address)
            .block_id(block_id)
            .await
            .map_err(|e| eyre::eyre!("Error getting code: {e}"))?;

        AngstromPoolConfigStore::try_from(code.as_ref()).map_err(|e| {
            eyre::eyre!("Failed to deserialize code into AngstromPoolConfigStore: {e}")
        })
    }

    pub fn all_entries(&self) -> &HashMap<AngstromPoolPartialKey, AngPoolConfigEntry> {
        &self.entries
    }
}

impl TryFrom<&[u8]> for AngstromPoolConfigStore {
    type Error = eyre::ErrReport;

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        if value.is_empty() {
            return Ok(Self::default());
        }

        if value.first() != Some(&0) {
            return Err(eyre::eyre!(
                "Invalid encoded entries: must start with a safety byte of 0"
            ));
        }

        let adjusted_entries = &value[1..];
        if adjusted_entries.len() % POOL_CONFIG_STORE_ENTRY_SIZE != 0 {
            return Err(eyre::eyre!(
                "Invalid encoded entries: incorrect length after removing safety byte"
            ));
        }
        let entries = adjusted_entries
            .chunks(POOL_CONFIG_STORE_ENTRY_SIZE)
            .enumerate()
            .map(|(index, chunk)| {
                let pool_partial_key =
                    AngstromPoolPartialKey(<[u8; 27]>::try_from(&chunk[0..27]).unwrap());
                let tick_spacing = u16::from_be_bytes([chunk[27], chunk[28]]);
                let fee_in_e6 = u32::from_be_bytes([0, chunk[29], chunk[30], chunk[31]]);
                (
                    pool_partial_key,
                    AngPoolConfigEntry {
                        _pool_partial_key: pool_partial_key,
                        tick_spacing,
                        fee_in_e6,
                        _store_index: index,
                    },
                )
            })
            .collect();

        Ok(AngstromPoolConfigStore { entries })
    }
}

#[derive(Debug, Copy, Clone)]
pub struct AngPoolConfigEntry {
    pub _pool_partial_key: AngstromPoolPartialKey,
    pub tick_spacing: u16,
    pub fee_in_e6: u32,
    pub _store_index: usize,
}

#[derive(Debug, Hash, Eq, PartialEq, Copy, Clone)]
pub struct AngstromPoolPartialKey([u8; 27]);

impl Deref for AngstromPoolPartialKey {
    type Target = [u8; 27];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

sol! {
    function getPoolByKey(bytes27 key) external view returns (address asset0, address asset1);
}

pub async fn tokens_by_partial_pool_key<P: Provider>(
    provider: &P,
    controller_v1_address: Address,
    pool_partial_key: AngstromPoolPartialKey,
    block_id: BlockId,
) -> eyre::Result<(Address, Address)> {
    let out = view_call(
        provider,
        block_id,
        controller_v1_address,
        getPoolByKeyCall {
            key: FixedBytes::from(*pool_partial_key),
        },
    )
    .await?;

    Ok((out.asset0, out.asset1))
}

async fn view_call<P, IC>(
    provider: &P,
    block_id: BlockId,
    contract: Address,
    call: IC,
) -> eyre::Result<IC::Return>
where
    P: Provider,
    IC: SolCall + Send,
{
    let tx = TransactionRequest {
        to: Some(TxKind::Call(contract)),
        input: TransactionInput::both(call.abi_encode().into()),
        ..Default::default()
    };

    let data = provider.call(tx).block(block_id).await?;

    Ok(IC::abi_decode_returns(&data)?)
}
