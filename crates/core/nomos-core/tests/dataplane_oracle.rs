//! Verifier oracle tests for `nomos_core::dataplane` (storage boundaries, FIEMAP LBA math,
//! GGUF v3 4 KiB alignment, and Cezanne SMU clock frame decoding).

use nomos_core::dataplane::{
    BTRFS_SUPER_MAGIC, DataplaneFsAssessment, DataplaneFsVariance, DataplaneStorageRole,
    EXT4_SUPER_MAGIC, FIEMAP_EXTENT_DELALLOC, FIEMAP_EXTENT_ENCODED, FIEMAP_EXTENT_NOT_ALIGNED,
    FIEMAP_EXTENT_SHARED, FIEMAP_EXTENT_UNKNOWN, FIEMAP_EXTENT_UNWRITTEN, FiemapError,
    FiemapExtentInput, GGUF_MAGIC, GGUF_V3_VERSION, GgufAlignmentError, GgufV3Layout,
    NamespaceLbaSpan, SMU_CLOCK_MAX_MHZ, SMU_CLOCK_MIN_MHZ, SmuClockError, SmuClockFrame,
    TMPFS_MAGIC, XFS_SB_MAGIC, assess_dataplane_fs, decode_smu_pm_clocks, translate_fiemap_extent,
    validate_gguf_v3_alignment,
};

#[test]
fn dataplane_filesystem_truth_table_oracle() {
    use DataplaneFsAssessment as A;
    use DataplaneFsVariance as V;
    use DataplaneStorageRole as R;

    let cases = [
        // 0 magic is always Indeterminate (N13: unknown evidence never implies Variance).
        (0, false, R::ControlPlaneOs, A::Indeterminate),
        (0, true, R::RawNamespaceFiemap, A::Indeterminate),
        // Control plane allows Ext4, XFS, and Btrfs; rejects tmpfs or unknown magic.
        (EXT4_SUPER_MAGIC, false, R::ControlPlaneOs, A::Satisfied),
        (XFS_SB_MAGIC, false, R::ControlPlaneOs, A::Satisfied),
        (BTRFS_SUPER_MAGIC, false, R::ControlPlaneOs, A::Satisfied),
        (
            TMPFS_MAGIC,
            false,
            R::ControlPlaneOs,
            A::Variance(V::UnsupportedFilesystemMagic(TMPFS_MAGIC)),
        ),
        // Dataplane roles: Ext4 and XFS satisfy; Btrfs is Variance even with nodatacow.
        (EXT4_SUPER_MAGIC, false, R::DirectWeightStream, A::Satisfied),
        (XFS_SB_MAGIC, false, R::KvCacheSpillSlab, A::Satisfied),
        (EXT4_SUPER_MAGIC, false, R::RawNamespaceFiemap, A::Satisfied),
        (
            BTRFS_SUPER_MAGIC,
            false,
            R::DirectWeightStream,
            A::Variance(V::CowChecksumsAndLbaDrift),
        ),
        (
            BTRFS_SUPER_MAGIC,
            true,
            R::DirectWeightStream,
            A::Variance(V::NoDataCowSnapshotCowOnce),
        ),
        (
            BTRFS_SUPER_MAGIC,
            true,
            R::KvCacheSpillSlab,
            A::Variance(V::NoDataCowSnapshotCowOnce),
        ),
        (
            BTRFS_SUPER_MAGIC,
            true,
            R::RawNamespaceFiemap,
            A::Variance(V::NoDataCowSnapshotCowOnce),
        ),
        (
            TMPFS_MAGIC,
            false,
            R::DirectWeightStream,
            A::Variance(V::UnsupportedFilesystemMagic(TMPFS_MAGIC)),
        ),
    ];

    for (magic, nocow, role, expected) in cases {
        assert_eq!(
            assess_dataplane_fs(magic, nocow, role),
            expected,
            "magic={magic:#x} nocow={nocow} role={role:?}"
        );
    }
}

#[test]
fn fiemap_partition_offset_and_flag_rejection_oracle() {
    // g15-01 nvme0n1p2 partition start = 2,099,200 sectors (512 B/sector = 1,025 MiB).
    let part_start = 2_099_200_u64;
    let extent = FiemapExtentInput {
        fe_logical: 0,
        fe_physical: 8_388_608, // 8 MiB into partition = 16,384 sectors
        length: 4_194_304,      // 4 MiB = 8,192 sectors
        flags: 0,
    };

    let span = translate_fiemap_extent(part_start, 512, extent).expect("aligned extent");
    assert_eq!(
        span,
        NamespaceLbaSpan {
            start_lba: 2_099_200 + 16_384,
            sector_count: 8_192,
            byte_len: 4_194_304,
        }
    );

    // Every unsafe or CoW-mutated extent flag must fail closed.
    for bad_flag in [
        FIEMAP_EXTENT_UNKNOWN,
        FIEMAP_EXTENT_DELALLOC,
        FIEMAP_EXTENT_ENCODED,
        FIEMAP_EXTENT_NOT_ALIGNED,
        FIEMAP_EXTENT_UNWRITTEN,
        FIEMAP_EXTENT_SHARED,
    ] {
        let dirty = FiemapExtentInput {
            flags: bad_flag,
            ..extent
        };
        assert_eq!(
            translate_fiemap_extent(part_start, 512, dirty),
            Err(FiemapError::UnsupportedExtentFlags(bad_flag))
        );
    }

    // Unaligned physical offset or length for O_DIRECT must be rejected.
    assert_eq!(
        translate_fiemap_extent(
            part_start,
            512,
            FiemapExtentInput {
                fe_physical: 512,
                ..extent
            }
        ),
        Err(FiemapError::UnalignedDirectIo)
    );
    assert_eq!(
        translate_fiemap_extent(
            part_start,
            512,
            FiemapExtentInput {
                length: 512,
                ..extent
            }
        ),
        Err(FiemapError::UnalignedDirectIo)
    );
    assert_eq!(
        translate_fiemap_extent(part_start, 0, extent),
        Err(FiemapError::InvalidSectorSize)
    );
    assert_eq!(
        translate_fiemap_extent(part_start, 500, extent),
        Err(FiemapError::InvalidSectorSize)
    );
    assert_eq!(
        translate_fiemap_extent(part_start, 8192, extent),
        Err(FiemapError::InvalidSectorSize)
    );
    assert_eq!(
        translate_fiemap_extent(u64::MAX - 10, 512, extent),
        Err(FiemapError::Overflow)
    );
}

#[test]
fn gguf_v3_4k_alignment_oracle() {
    let valid_layout = GgufV3Layout {
        magic: GGUF_MAGIC,
        version: GGUF_V3_VERSION,
        alignment: 4096,
        data_offset: 8192,
    };
    let valid_tensors = [0_u64, 4096, 16_384, 1_048_576];
    let total_tensors = validate_gguf_v3_alignment(valid_layout, &valid_tensors)
        .expect("4 KiB-aligned GGUF v3 layout");
    assert_eq!(total_tensors, 4);

    assert_eq!(
        validate_gguf_v3_alignment(
            GgufV3Layout {
                magic: *b"BAD!",
                ..valid_layout
            },
            &valid_tensors
        ),
        Err(GgufAlignmentError::InvalidMagic)
    );
    assert_eq!(
        validate_gguf_v3_alignment(
            GgufV3Layout {
                version: 2,
                ..valid_layout
            },
            &valid_tensors
        ),
        Err(GgufAlignmentError::UnsupportedVersion(2))
    );
    assert_eq!(
        validate_gguf_v3_alignment(
            GgufV3Layout {
                alignment: 32,
                ..valid_layout
            },
            &valid_tensors
        ),
        Err(GgufAlignmentError::InvalidAlignment(32))
    );
    assert_eq!(
        validate_gguf_v3_alignment(
            GgufV3Layout {
                data_offset: 4096 + 32,
                ..valid_layout
            },
            &valid_tensors
        ),
        Err(GgufAlignmentError::UnalignedDataOffset(4096 + 32))
    );
    assert_eq!(
        validate_gguf_v3_alignment(valid_layout, &[0, 4096 + 64]),
        Err(GgufAlignmentError::UnalignedTensorOffset {
            index: 1,
            offset: 4096 + 64,
        })
    );
    assert_eq!(
        validate_gguf_v3_alignment(valid_layout, &[8192, 4096]),
        Err(GgufAlignmentError::NonMonotonicTensorOffset {
            index: 1,
            offset: 4096,
        })
    );
}

#[test]
fn smu_pm_clock_frame_decoding_oracle() {
    let mut raw = [0_u8; 32];
    raw[0..4].copy_from_slice(&1600.0_f32.to_le_bytes()); // FCLK
    raw[4..8].copy_from_slice(&1600.0_f32.to_le_bytes()); // UCLK
    raw[8..12].copy_from_slice(&1600.0_f32.to_le_bytes()); // MCLK
    raw[12..16].copy_from_slice(&600.0_f32.to_le_bytes()); // SOCCLK

    let decoded = decode_smu_pm_clocks(&raw, [0, 4, 8, 12]).expect("valid SMU clock frame");
    assert_eq!(
        decoded,
        SmuClockFrame {
            fclk_mhz: 1600,
            uclk_mhz: 1600,
            mclk_mhz: 1600,
            socclk_mhz: 600,
        }
    );

    assert_eq!(
        decode_smu_pm_clocks(&raw[..12], [0, 4, 8, 12]),
        Err(SmuClockError::TruncatedFrame)
    );

    let mut bad_nan = raw;
    bad_nan[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(
        decode_smu_pm_clocks(&bad_nan, [0, 4, 8, 12]),
        Err(SmuClockError::InvalidClockReading)
    );

    let mut out_of_range = raw;
    out_of_range[4..8].copy_from_slice(&(SMU_CLOCK_MAX_MHZ as f32 + 10.0).to_le_bytes());
    assert_eq!(
        decode_smu_pm_clocks(&out_of_range, [0, 4, 8, 12]),
        Err(SmuClockError::InvalidClockReading)
    );
    let mut too_low = raw;
    too_low[8..12].copy_from_slice(&(SMU_CLOCK_MIN_MHZ as f32 - 10.0).to_le_bytes());
    assert_eq!(
        decode_smu_pm_clocks(&too_low, [0, 4, 8, 12]),
        Err(SmuClockError::InvalidClockReading)
    );
}

#[test]
fn moe_three_tier_budget_planner_oracle() {
    use nomos_core::dataplane::{
        MIN_HARDWARE_PARCEL_BYTES, MoePlanError, MoeTierBudgetInput, plan_moe_tier_budget,
    };

    // Edge appliance with 3.70 GiB usable VRAM, 1.30 GiB backbone+KV, 2.50 GiB pinned RAM arena,
    // 22 MoE layers x 32 experts = 704 experts of 6,193,152 B (4 KiB-aligned ~6.19 MB each).
    let expert_parcel = 1512 * 4096;
    let q4_plan = plan_moe_tier_budget(&MoeTierBudgetInput {
        usable_vram_bytes: 3_974_103_040,
        shared_backbone_and_kv_bytes: 1_395_864_320,
        pinned_ram_arena_bytes: 2_684_354_560,
        num_moe_layers: 22,
        experts_per_layer: 32,
        expert_parcel_bytes: expert_parcel,
        min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
    })
    .expect("valid Q4 MoE tier plan");

    assert_eq!(q4_plan.total_experts, 704);
    assert_eq!(q4_plan.vram_expert_slots, 416);
    assert_eq!(q4_plan.ram_expert_slots, 288);
    assert_eq!(q4_plan.nvme_paged_experts, 0);
    assert_eq!(
        q4_plan.vram_reserved_bytes,
        1_395_864_320 + 416 * expert_parcel
    );
    assert_eq!(q4_plan.ram_reserved_bytes, 288 * expert_parcel);
    assert!(!q4_plan.parcel_below_hardware_floor);

    // Oversubscribed Q8 scenario spills remaining experts to NVMe paging tier.
    let q8_parcel = 2640 * 4096;
    let q8_plan = plan_moe_tier_budget(&MoeTierBudgetInput {
        usable_vram_bytes: 3_974_103_040,
        shared_backbone_and_kv_bytes: 1_500_000_000,
        pinned_ram_arena_bytes: 2_147_483_648,
        num_moe_layers: 22,
        experts_per_layer: 32,
        expert_parcel_bytes: q8_parcel,
        min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
    })
    .expect("valid Q8 oversubscribed MoE tier plan");
    assert_eq!(
        q8_plan.vram_expert_slots + q8_plan.ram_expert_slots + q8_plan.nvme_paged_experts,
        704
    );
    assert!(q8_plan.nvme_paged_experts > 0);

    // Small parcel below 256 KiB hardware floor is flagged.
    let fine_plan = plan_moe_tier_budget(&MoeTierBudgetInput {
        usable_vram_bytes: 1_000_000_000,
        shared_backbone_and_kv_bytes: 200_000_000,
        pinned_ram_arena_bytes: 200_000_000,
        num_moe_layers: 4,
        experts_per_layer: 8,
        expert_parcel_bytes: 65_536,
        min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
    })
    .expect("small-parcel plan");
    assert!(fine_plan.parcel_below_hardware_floor);

    // Negative controls: backbone overflow, unaligned parcel, zero counts, overflow.
    assert_eq!(
        plan_moe_tier_budget(&MoeTierBudgetInput {
            usable_vram_bytes: 1_000_000,
            shared_backbone_and_kv_bytes: 1_000_001,
            pinned_ram_arena_bytes: 4_096_000,
            num_moe_layers: 2,
            experts_per_layer: 4,
            expert_parcel_bytes: 4096,
            min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
        }),
        Err(MoePlanError::BackboneExceedsVram)
    );
    assert_eq!(
        plan_moe_tier_budget(&MoeTierBudgetInput {
            usable_vram_bytes: 1_000_000,
            shared_backbone_and_kv_bytes: 100_000,
            pinned_ram_arena_bytes: 100_000,
            num_moe_layers: 2,
            experts_per_layer: 4,
            expert_parcel_bytes: 5000,
            min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
        }),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        plan_moe_tier_budget(&MoeTierBudgetInput {
            usable_vram_bytes: 1_000_000,
            shared_backbone_and_kv_bytes: 100_000,
            pinned_ram_arena_bytes: 100_000,
            num_moe_layers: 0,
            experts_per_layer: 4,
            expert_parcel_bytes: 4096,
            min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
        }),
        Err(MoePlanError::ZeroLayersOrExperts)
    );
    assert_eq!(
        plan_moe_tier_budget(&MoeTierBudgetInput {
            usable_vram_bytes: u64::MAX,
            shared_backbone_and_kv_bytes: 0,
            pinned_ram_arena_bytes: 0,
            num_moe_layers: u32::MAX,
            experts_per_layer: 2,
            expert_parcel_bytes: 4096,
            min_parcel_bytes: MIN_HARDWARE_PARCEL_BYTES,
        }),
        Err(MoePlanError::ArithmeticOverflow)
    );
}

#[test]
fn moe_cpu_vs_pcie_crossover_oracle() {
    use nomos_core::dataplane::{
        CrossoverInput, ExpertExecutionMode, MoePlanError, select_expert_execution_mode,
    };

    let base = CrossoverInput {
        batch_tokens: 1,
        cpu_ram_bw_mb_s: 19_000,
        pcie_h2d_bw_mb_s: 6_680,
        gpu_vram_bw_mb_s: 192_000,
    };
    assert_eq!(
        select_expert_execution_mode(&base),
        Ok(ExpertExecutionMode::CpuInPlaceAvx)
    );
    assert_eq!(
        select_expert_execution_mode(&CrossoverInput {
            batch_tokens: 2,
            ..base
        }),
        Ok(ExpertExecutionMode::CpuInPlaceAvx)
    );
    assert_eq!(
        select_expert_execution_mode(&CrossoverInput {
            batch_tokens: 3,
            ..base
        }),
        Ok(ExpertExecutionMode::GpuAsyncH2dDma)
    );
    assert_eq!(
        select_expert_execution_mode(&CrossoverInput {
            batch_tokens: 16,
            ..base
        }),
        Ok(ExpertExecutionMode::GpuAsyncH2dDma)
    );

    // Zero batch or bandwidth must fail closed.
    assert_eq!(
        select_expert_execution_mode(&CrossoverInput {
            batch_tokens: 0,
            ..base
        }),
        Err(MoePlanError::ZeroBatchOrBandwidth)
    );
    assert_eq!(
        select_expert_execution_mode(&CrossoverInput {
            pcie_h2d_bw_mb_s: 0,
            ..base
        }),
        Err(MoePlanError::ZeroBatchOrBandwidth)
    );
}

#[test]
fn moe_expert_slab_cache_clock_eviction_oracle() {
    use nomos_core::dataplane::{ExpertSlabCache, MoePlanError, SlabAccessDecision};

    assert_eq!(
        ExpertSlabCache::try_new(0),
        Err(MoePlanError::ZeroCacheCapacity)
    );

    let mut cache = ExpertSlabCache::try_new(2).expect("two-slot slab cache");
    assert_eq!(
        cache.access(10, 4096, 8192),
        Ok(SlabAccessDecision::PageInFixed {
            slot_index: 0,
            evicted_key: None,
            file_offset_4k: 4096,
            byte_len_4k: 8192,
        })
    );
    assert_eq!(
        cache.access(20, 12288, 8192),
        Ok(SlabAccessDecision::PageInFixed {
            slot_index: 1,
            evicted_key: None,
            file_offset_4k: 12288,
            byte_len_4k: 8192,
        })
    );
    // Hit on key 10 marks slot 0 referenced so clock hand skips it and evicts slot 1 (key 20).
    assert_eq!(
        cache.access(10, 4096, 8192),
        Ok(SlabAccessDecision::Hit { slot_index: 0 })
    );
    assert_eq!(
        cache.access(30, 20480, 8192),
        Ok(SlabAccessDecision::PageInFixed {
            slot_index: 1,
            evicted_key: Some(20),
            file_offset_4k: 20480,
            byte_len_4k: 8192,
        })
    );
    // Clock hand wrapped to slot 0 whose reference bit was cleared on the previous sweep,
    // so key 40 evicts slot 0 (key 10); hitting key 40 then forces key 50 to evict newly
    // inserted unreferenced slot 1 (key 30).
    assert_eq!(
        cache.access(40, 28672, 8192),
        Ok(SlabAccessDecision::PageInFixed {
            slot_index: 0,
            evicted_key: Some(10),
            file_offset_4k: 28672,
            byte_len_4k: 8192,
        })
    );
    // Hitting slot 1 (key 30) while newly inserted slot 0 (key 40) is unreferenced
    // must evict slot 0 (key 40), distinguishing referenced=false vs referenced=true on insert.
    assert_eq!(
        cache.access(30, 20480, 8192),
        Ok(SlabAccessDecision::Hit { slot_index: 1 })
    );
    assert_eq!(
        cache.access(50, 36864, 8192),
        Ok(SlabAccessDecision::PageInFixed {
            slot_index: 0,
            evicted_key: Some(40),
            file_offset_4k: 36864,
            byte_len_4k: 8192,
        })
    );
    // Unaligned offset or zero length fails closed.
    assert_eq!(
        cache.access(40, 4097, 8192),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        cache.access(40, 4096, 0),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
}
