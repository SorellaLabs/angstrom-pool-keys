mod internal;

use alloy_eips::BlockId;
use alloy_primitives::Address;
use alloy_primitives::aliases::{I24, U24};
use alloy_provider::Provider;

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct PoolKeyWithAngstromFee {
    pub inner: PoolKey,
    pub pool_fee_in_e6: U24,
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub struct PoolKey {
    pub currency0: Address,
    pub currency1: Address,
    // can be the dynamic fee flag
    pub fee: U24,
    pub tick_spacing: I24,
    pub hooks: Address,
}

pub async fn angstrom_pool_keys<P: Provider>(
    provider: &P,
    angstrom_address: Address,
    controller_v1_address: Address,
    block_id: Option<BlockId>,
) -> eyre::Result<Vec<PoolKeyWithAngstromFee>> {
    let block_id = block_id.unwrap_or(BlockId::latest());
    let config_store = crate::internal::AngstromPoolConfigStore::load_from_chain(
        angstrom_address,
        block_id,
        provider,
    )
    .await?;

    let partial_key_entries = config_store.all_entries();

    Ok(
        futures::future::try_join_all(partial_key_entries.iter().map(
            async |(pool_partial_key, config)| {
                let (t0, t1) = crate::internal::tokens_by_partial_pool_key(
                    provider,
                    controller_v1_address,
                    *pool_partial_key,
                    block_id,
                )
                .await?;
                let pool_key = PoolKey {
                    currency0: t0,
                    currency1: t1,
                    fee: U24::from(0x800000),
                    tick_spacing: I24::unchecked_from(config.tick_spacing),
                    hooks: angstrom_address,
                };
                eyre::Ok(PoolKeyWithAngstromFee {
                    inner: pool_key,
                    pool_fee_in_e6: U24::from(config.fee_in_e6),
                })
            },
        ))
        .await?,
    )
}

#[cfg(test)]
mod tests {
    use alloy_primitives::address;
    use alloy_provider::ProviderBuilder;

    use super::*;

    #[tokio::test]
    async fn test_get_angstrom_pool_keys() {
        dotenv::dotenv().ok();

        // mainnet addresses
        let angstrom_address = address!("0x0000000aa232009084Bd71A5797d089AA4Edfad4");
        let controller_v1_address = address!("0x1746484EA5e11C75e009252c102C8C33e0315fD4");
        let block_id = BlockId::from(23320760);

        let provider = ProviderBuilder::new()
            .connect(&std::env::var("ETH_RPC_URL").unwrap())
            .await
            .unwrap();

        let pool_keys = angstrom_pool_keys(
            &provider,
            angstrom_address,
            controller_v1_address,
            Some(block_id),
        )
        .await
        .unwrap();

        let expected_key0 = PoolKeyWithAngstromFee {
            inner: PoolKey {
                currency0: address!("0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2"),
                currency1: address!("0xdac17f958d2ee523a2206206994597c13d831ec7"),
                fee: U24::from(0x800000),
                tick_spacing: I24::unchecked_from(10),
                hooks: angstrom_address,
            },
            pool_fee_in_e6: U24::from(350_u64),
        };

        let expected_key1 = PoolKeyWithAngstromFee {
            inner: PoolKey {
                currency0: address!("0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48"),
                currency1: address!("0xc02aaa39b223fe8d0a0e5c4f27ead9083c756cc2"),
                fee: U24::from(0x800000),
                tick_spacing: I24::unchecked_from(10),
                hooks: angstrom_address,
            },
            pool_fee_in_e6: U24::from(350_u64),
        };

        assert_eq!(pool_keys.len(), 2);
        assert!(pool_keys.contains(&expected_key0));
        assert!(pool_keys.contains(&expected_key1));
    }
}
