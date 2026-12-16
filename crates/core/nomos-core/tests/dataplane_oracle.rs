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

#[test]
fn moe_variable_pin_manifest_oracle() {
    use nomos_core::dataplane::{
        ExpertPinCandidate, MoePlanError, PinManifestBudget, plan_variable_pin_manifest,
    };

    const Q4_EXPERT: u64 = 6_193_152; // 1512 * 4096
    const Q6_EXPERT: u64 = 7_139_328; // 1743 * 4096

    // Nominal budget: available VRAM after backbone = 20_000_000, safety headroom = 6_000_000,
    // leaving 14_000_000 bytes for experts.
    // Ranked order: (1, 0) [freq 500, Q6 7_139_328] -> fits (7_139_328)
    //               (0, 2) [freq 400, Q6 7_139_328] -> 14_278_656 > 14_000_000 -> cold
    //               (0, 1) [freq 300, Q4 6_193_152] -> 13_332_480 <= 14_000_000 -> fits!
    //               (2, 1) [freq 300, Q4 6_193_152] -> tie-breaks after (0, 1), doesn't fit -> cold
    //               (0, 5) [freq 300, Q4 6_193_152] -> tie-breaks after (0, 1) before (2, 1) -> cold
    let candidates = [
        ExpertPinCandidate {
            layer: 2,
            expert: 1,
            byte_len_4k: Q4_EXPERT,
            frequency: 300,
        },
        ExpertPinCandidate {
            layer: 0,
            expert: 2,
            byte_len_4k: Q6_EXPERT,
            frequency: 400,
        },
        ExpertPinCandidate {
            layer: 0,
            expert: 5,
            byte_len_4k: Q4_EXPERT,
            frequency: 300,
        },
        ExpertPinCandidate {
            layer: 1,
            expert: 0,
            byte_len_4k: Q6_EXPERT,
            frequency: 500,
        },
        ExpertPinCandidate {
            layer: 0,
            expert: 1,
            byte_len_4k: Q4_EXPERT,
            frequency: 300,
        },
    ];

    let nominal = plan_variable_pin_manifest(
        &PinManifestBudget {
            usable_vram_bytes: 30_000_000,
            shared_backbone_and_kv_bytes: 10_000_000,
            safety_headroom_bytes: 6_000_000,
            min_headroom_bytes: 2_000_000,
        },
        &candidates,
    )
    .expect("valid variable-size pin manifest");

    assert!(!nominal.headroom_shrunk);
    assert_eq!(nominal.effective_headroom_bytes, 6_000_000);
    assert_eq!(nominal.pinned.len(), 2);
    assert_eq!(nominal.pinned[0].layer, 1);
    assert_eq!(nominal.pinned[0].expert, 0);
    assert_eq!(nominal.pinned[1].layer, 0);
    assert_eq!(nominal.pinned[1].expert, 1);
    assert_eq!(nominal.cold_experts, 3);
    assert_eq!(nominal.pinned_bytes, Q6_EXPERT + Q4_EXPERT);
    assert_eq!(
        nominal.vram_reserved_bytes,
        10_000_000 + Q6_EXPERT + Q4_EXPERT + 6_000_000
    );

    // Exact byte-budget fit boundary: next == expert_budget must be pinned, and
    // equal-frequency tie-breaking orders ascending by (layer, expert).
    let exact_tie = plan_variable_pin_manifest(
        &PinManifestBudget {
            usable_vram_bytes: 10_000_000 + Q4_EXPERT + Q4_EXPERT + 1_000_000,
            shared_backbone_and_kv_bytes: 10_000_000,
            safety_headroom_bytes: 1_000_000,
            min_headroom_bytes: 1_000_000,
        },
        &[
            ExpertPinCandidate {
                layer: 1,
                expert: 0,
                byte_len_4k: Q4_EXPERT,
                frequency: 50,
            },
            ExpertPinCandidate {
                layer: 0,
                expert: 3,
                byte_len_4k: Q4_EXPERT,
                frequency: 50,
            },
            ExpertPinCandidate {
                layer: 0,
                expert: 1,
                byte_len_4k: Q4_EXPERT,
                frequency: 50,
            },
        ],
    )
    .expect("exact-fit manifest");
    assert!(!exact_tie.headroom_shrunk);
    assert_eq!(exact_tie.pinned.len(), 2);
    assert_eq!(
        (exact_tie.pinned[0].layer, exact_tie.pinned[0].expert),
        (0, 1)
    );
    assert_eq!(
        (exact_tie.pinned[1].layer, exact_tie.pinned[1].expert),
        (0, 3)
    );
    assert_eq!(exact_tie.cold_experts, 1);
    assert_eq!(exact_tie.pinned_bytes, 2 * Q4_EXPERT);

    // Exact safety-headroom boundary (available == safety_headroom_bytes) does NOT shrink headroom.
    let at_safety = plan_variable_pin_manifest(
        &PinManifestBudget {
            usable_vram_bytes: 16_000_000,
            shared_backbone_and_kv_bytes: 10_000_000,
            safety_headroom_bytes: 6_000_000,
            min_headroom_bytes: 2_000_000,
        },
        &candidates[..1],
    )
    .expect("at-safety boundary");
    assert!(!at_safety.headroom_shrunk);
    assert_eq!(at_safety.effective_headroom_bytes, 6_000_000);
    assert_eq!(at_safety.pinned.len(), 0);
    assert_eq!(at_safety.cold_experts, 1);

    // Tight VRAM below safety_headroom_bytes automatically shrinks headroom to min_headroom_bytes.
    let shrunk = plan_variable_pin_manifest(
        &PinManifestBudget {
            usable_vram_bytes: 10_000_000 + Q4_EXPERT + 2_000_000,
            shared_backbone_and_kv_bytes: 10_000_000,
            safety_headroom_bytes: Q4_EXPERT + 2_000_001,
            min_headroom_bytes: 2_000_000,
        },
        &candidates[..1],
    )
    .expect("shrunk-headroom manifest");
    assert!(shrunk.headroom_shrunk);
    assert_eq!(shrunk.effective_headroom_bytes, 2_000_000);
    assert_eq!(shrunk.pinned.len(), 1);
    assert_eq!(shrunk.pinned_bytes, Q4_EXPERT);

    // Zero headroom boundary where available == 0 == min_headroom_bytes succeeds with 0 pinned.
    let zero_headroom = plan_variable_pin_manifest(
        &PinManifestBudget {
            usable_vram_bytes: 10_000_000,
            shared_backbone_and_kv_bytes: 10_000_000,
            safety_headroom_bytes: 0,
            min_headroom_bytes: 0,
        },
        &candidates[..1],
    )
    .expect("zero-headroom boundary");
    assert!(!zero_headroom.headroom_shrunk);
    assert_eq!(zero_headroom.pinned.len(), 0);
    assert_eq!(zero_headroom.vram_reserved_bytes, 10_000_000);

    // Negative controls: inverted headroom, backbone > VRAM, available < min_headroom,
    // unaligned or zero parcel, and duplicate (layer, expert).
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 30_000_000,
                shared_backbone_and_kv_bytes: 10_000_000,
                safety_headroom_bytes: 1_000_000,
                min_headroom_bytes: 1_000_001,
            },
            &[],
        ),
        Err(MoePlanError::InvalidHeadroomBounds)
    );
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 10_000_000,
                shared_backbone_and_kv_bytes: 10_000_001,
                safety_headroom_bytes: 0,
                min_headroom_bytes: 0,
            },
            &[],
        ),
        Err(MoePlanError::BackboneExceedsVram)
    );
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 11_999_999,
                shared_backbone_and_kv_bytes: 10_000_000,
                safety_headroom_bytes: 4_000_000,
                min_headroom_bytes: 2_000_000,
            },
            &[],
        ),
        Err(MoePlanError::BackboneExceedsVram)
    );
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 30_000_000,
                shared_backbone_and_kv_bytes: 10_000_000,
                safety_headroom_bytes: 2_000_000,
                min_headroom_bytes: 1_000_000,
            },
            &[ExpertPinCandidate {
                layer: 0,
                expert: 0,
                byte_len_4k: 0,
                frequency: 10,
            }],
        ),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 30_000_000,
                shared_backbone_and_kv_bytes: 10_000_000,
                safety_headroom_bytes: 2_000_000,
                min_headroom_bytes: 1_000_000,
            },
            &[ExpertPinCandidate {
                layer: 0,
                expert: 0,
                byte_len_4k: 4097,
                frequency: 10,
            }],
        ),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        plan_variable_pin_manifest(
            &PinManifestBudget {
                usable_vram_bytes: 30_000_000,
                shared_backbone_and_kv_bytes: 10_000_000,
                safety_headroom_bytes: 2_000_000,
                min_headroom_bytes: 1_000_000,
            },
            &[
                ExpertPinCandidate {
                    layer: 3,
                    expert: 7,
                    byte_len_4k: Q4_EXPERT,
                    frequency: 10,
                },
                ExpertPinCandidate {
                    layer: 3,
                    expert: 7,
                    byte_len_4k: Q4_EXPERT,
                    frequency: 20,
                },
            ],
        ),
        Err(MoePlanError::DuplicateExpertEntry)
    );
}

#[test]
fn moe_lookahead_prefetch_scheduler_oracle() {
    use nomos_core::dataplane::{
        ExpertId, LookaheadConfig, LookaheadPrefetchPlan, MoePlanError, plan_lookahead_prefetch,
    };

    let cfg = LookaheadConfig {
        distance: 2,
        candidate_width: 5,
        total_moe_layers: 22,
    };

    // At current_layer = 4, target_layer = 6.
    // VRAM pinned has (6, 3) and unrelated (5, 9).
    // Resident slots has (6, 11) and unrelated (7, 1).
    // Predicted list has duplicates and exceeds candidate_width (5):
    // First 5: [3, 9, 11, 9, 1]; trailing [20, 21] must be truncated.
    let plan = plan_lookahead_prefetch(
        &cfg,
        4,
        &[3, 9, 11, 9, 1, 20, 21],
        &[
            ExpertId {
                layer: 6,
                expert: 3,
            },
            ExpertId {
                layer: 5,
                expert: 9,
            },
        ],
        &[
            ExpertId {
                layer: 6,
                expert: 11,
            },
            ExpertId {
                layer: 7,
                expert: 1,
            },
        ],
    )
    .expect("valid lookahead prefetch plan");

    assert_eq!(
        plan,
        LookaheadPrefetchPlan {
            target_layer: Some(6),
            to_prefetch: vec![
                ExpertId {
                    layer: 6,
                    expert: 9,
                },
                ExpertId {
                    layer: 6,
                    expert: 1,
                },
            ],
        }
    );

    // Exact last valid target layer (19 + 2 == 21 < 22) produces Some(21).
    let last_valid =
        plan_lookahead_prefetch(&cfg, 19, &[4], &[], &[]).expect("last valid lookahead layer");
    assert_eq!(
        last_valid,
        LookaheadPrefetchPlan {
            target_layer: Some(21),
            to_prefetch: vec![ExpertId {
                layer: 21,
                expert: 4,
            }],
        }
    );

    // Target layer at or past total_moe_layers (20 + 2 == 22) returns None and empty prefetch.
    let past_end = plan_lookahead_prefetch(&cfg, 20, &[4, 5], &[], &[])
        .expect("past-end lookahead returns empty");
    assert_eq!(
        past_end,
        LookaheadPrefetchPlan {
            target_layer: None,
            to_prefetch: vec![],
        }
    );

    // Negative controls: zero distance, zero width, zero total layers, current_layer >= total.
    assert_eq!(
        plan_lookahead_prefetch(&LookaheadConfig { distance: 0, ..cfg }, 0, &[1], &[], &[],),
        Err(MoePlanError::InvalidLookaheadConfig)
    );
    assert_eq!(
        plan_lookahead_prefetch(
            &LookaheadConfig {
                candidate_width: 0,
                ..cfg
            },
            0,
            &[1],
            &[],
            &[],
        ),
        Err(MoePlanError::InvalidLookaheadConfig)
    );
    assert_eq!(
        plan_lookahead_prefetch(
            &LookaheadConfig {
                total_moe_layers: 0,
                ..cfg
            },
            0,
            &[1],
            &[],
            &[],
        ),
        Err(MoePlanError::InvalidLookaheadConfig)
    );
    assert_eq!(
        plan_lookahead_prefetch(&cfg, 22, &[1], &[], &[]),
        Err(MoePlanError::LayerOutOfRange)
    );
}

#[test]
fn moe_cold_expert_gate_weight_skip_oracle() {
    use nomos_core::dataplane::{
        ColdSkipDecision, ExpertTier, GATE_WEIGHT_BPS_SCALE, MoePlanError,
        evaluate_cold_expert_skip,
    };

    // VRAM-resident experts ALWAYS execute, even when gate weight is 0 and tau is 10_000.
    assert_eq!(
        evaluate_cold_expert_skip(ExpertTier::VramResident, 0, GATE_WEIGHT_BPS_SCALE),
        Ok(ColdSkipDecision::Execute)
    );
    assert_eq!(
        evaluate_cold_expert_skip(ExpertTier::VramResident, 500, 2_000),
        Ok(ColdSkipDecision::Execute)
    );

    // Cold experts (HostPinnedArena and NvmePaged) skip strictly below tau_bps (e.g. 2_000 = 0.20).
    for cold_tier in [ExpertTier::HostPinnedArena, ExpertTier::NvmePaged] {
        assert_eq!(
            evaluate_cold_expert_skip(cold_tier, 1_999, 2_000),
            Ok(ColdSkipDecision::SkipCold)
        );
        assert_eq!(
            evaluate_cold_expert_skip(cold_tier, 2_000, 2_000),
            Ok(ColdSkipDecision::Execute)
        );
        assert_eq!(
            evaluate_cold_expert_skip(cold_tier, 0, 0),
            Ok(ColdSkipDecision::Execute)
        );
        assert_eq!(
            evaluate_cold_expert_skip(cold_tier, GATE_WEIGHT_BPS_SCALE, GATE_WEIGHT_BPS_SCALE),
            Ok(ColdSkipDecision::Execute)
        );
        assert_eq!(
            evaluate_cold_expert_skip(cold_tier, 9_999, GATE_WEIGHT_BPS_SCALE),
            Ok(ColdSkipDecision::SkipCold)
        );
    }

    // Values above GATE_WEIGHT_BPS_SCALE (10_000) fail closed.
    assert_eq!(
        evaluate_cold_expert_skip(
            ExpertTier::HostPinnedArena,
            GATE_WEIGHT_BPS_SCALE + 1,
            2_000
        ),
        Err(MoePlanError::GateWeightOutOfRange)
    );
    assert_eq!(
        evaluate_cold_expert_skip(
            ExpertTier::HostPinnedArena,
            2_000,
            GATE_WEIGHT_BPS_SCALE + 1
        ),
        Err(MoePlanError::GateWeightOutOfRange)
    );
}

#[test]
fn moe_mixed_precision_knapsack_oracle() {
    use nomos_core::dataplane::{
        ExpertId, KnapsackAssignment, KnapsackBudget, KnapsackExpertCandidate, KnapsackPlan,
        KnapsackTierOption, MAX_KNAPSACK_CELLS, MoePlanError, ResidencyPrecisionTier,
        plan_mixed_precision_knapsack,
    };

    const UNIT_BYTES: u64 = 65_536; // 64 KiB (16 * 4096)

    let opt = |tier, size_units, gain_micro_nats| {
        Some(KnapsackTierOption {
            tier,
            size_units,
            gain_micro_nats,
        })
    };

    // Three resident tiers {VramLow, VramMid, VramHigh} with allow_cold = false (all-VRAM mode).
    // (0, 0): Low=(1u, 30), Mid=(2u, 60), High=(4u, 90), weight=10_000 -> 300k / 600k / 900k.
    // (0, 1): Low=(1u, 25), Mid=(2u, 55), High=(3u, 70), weight=10_000 -> 250k / 550k / 700k.
    // At C=4 with allow_cold=false: optimal is both VramMid (4u, 1_150_000).
    let pair = [
        KnapsackExpertCandidate {
            id: ExpertId {
                layer: 0,
                expert: 1,
            },
            routing_weight_q16: 10_000,
            resident_options: [
                opt(ResidencyPrecisionTier::VramLow, 1, 25),
                opt(ResidencyPrecisionTier::VramMid, 2, 55),
                opt(ResidencyPrecisionTier::VramHigh, 3, 70),
            ],
        },
        KnapsackExpertCandidate {
            id: ExpertId {
                layer: 0,
                expert: 0,
            },
            routing_weight_q16: 10_000,
            resident_options: [
                opt(ResidencyPrecisionTier::VramLow, 1, 30),
                opt(ResidencyPrecisionTier::VramMid, 2, 60),
                opt(ResidencyPrecisionTier::VramHigh, 4, 90),
            ],
        },
    ];

    let plan_c4 = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 4,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &pair,
    )
    .expect("all-VRAM 3-tier DP at C=4");
    assert_eq!(
        plan_c4,
        KnapsackPlan {
            assignments: vec![
                KnapsackAssignment {
                    id: ExpertId {
                        layer: 0,
                        expert: 0,
                    },
                    tier: ResidencyPrecisionTier::VramMid,
                    size_units: 2,
                    weighted_score: 600_000,
                },
                KnapsackAssignment {
                    id: ExpertId {
                        layer: 0,
                        expert: 1,
                    },
                    tier: ResidencyPrecisionTier::VramMid,
                    size_units: 2,
                    weighted_score: 550_000,
                },
            ],
            used_units: 4,
            used_bytes: 4 * UNIT_BYTES,
            total_weighted_score: 1_150_000,
        }
    );

    // Permutation invariance: reversed input produces identical canonical output.
    let pair_rev = [pair[1], pair[0]];
    let plan_c4_rev = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 4,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &pair_rev,
    )
    .expect("permutation-invariant DP");
    assert_eq!(plan_c4, plan_c4_rev);

    // At C=5 with allow_cold=false: (0,0)=VramMid (2u, 600k) + (0,1)=VramHigh (3u, 700k) = 1_300_000.
    let plan_c5 = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 5,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &pair,
    )
    .expect("exact DP at C=5");
    assert_eq!(plan_c5.used_units, 5);
    assert_eq!(plan_c5.used_bytes, 5 * UNIT_BYTES);
    assert_eq!(plan_c5.total_weighted_score, 1_300_000);
    assert_eq!(plan_c5.assignments[0].tier, ResidencyPrecisionTier::VramMid);
    assert_eq!(
        plan_c5.assignments[1].tier,
        ResidencyPrecisionTier::VramHigh
    );

    // Exact-fit VramHigh boundary: capacity_units == full_units (3) must admit VramHigh.
    let exact_high = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 3,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &pair[..1],
    )
    .expect("exact-fit VramHigh at C == 3");
    assert_eq!(exact_high.used_units, 3);
    assert_eq!(exact_high.total_weighted_score, 700_000);
    assert_eq!(
        exact_high.assignments[0].tier,
        ResidencyPrecisionTier::VramHigh
    );

    // All-VRAM infeasibility: 2 experts with min_units=1 each cannot fit in C=1 when allow_cold=false.
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 1,
                unit_bytes: UNIT_BYTES,
                allow_cold: false,
            },
            &pair,
        ),
        Err(MoePlanError::KnapsackInfeasible)
    );
    // Exact all-VRAM feasibility boundary: C=2 puts both in VramLow (1u + 1u = 2u).
    let all_low = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 2,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &pair,
    )
    .expect("exact all-VRAM feasibility at C=2");
    assert_eq!(all_low.used_units, 2);
    assert_eq!(all_low.total_weighted_score, 550_000);
    assert_eq!(all_low.assignments[0].tier, ResidencyPrecisionTier::VramLow);
    assert_eq!(all_low.assignments[1].tier, ResidencyPrecisionTier::VramLow);

    // Q0.16 routing-weight scaling (SM-DATAPLANE-007):
    // (0, 0) has higher raw sensitivity (500) but low weight (100 -> 50_000).
    // (0, 1) has lower raw sensitivity (200) but high weight (1_000 -> 200_000).
    // At C=1 with allow_cold=true, (0, 1) must win.
    let weighted = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 1,
            unit_bytes: UNIT_BYTES,
            allow_cold: true,
        },
        &[
            KnapsackExpertCandidate {
                id: ExpertId {
                    layer: 0,
                    expert: 0,
                },
                routing_weight_q16: 100,
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 1, 500),
                    opt(ResidencyPrecisionTier::VramHigh, 2, 900),
                    None,
                ],
            },
            KnapsackExpertCandidate {
                id: ExpertId {
                    layer: 0,
                    expert: 1,
                },
                routing_weight_q16: 1_000,
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 1, 200),
                    opt(ResidencyPrecisionTier::VramHigh, 2, 300),
                    None,
                ],
            },
        ],
    )
    .expect("Q0.16 weighted knapsack");
    assert_eq!(weighted.used_units, 1);
    assert_eq!(weighted.total_weighted_score, 200_000);
    assert_eq!(weighted.assignments[0].tier, ResidencyPrecisionTier::Cold);
    assert_eq!(
        weighted.assignments[1].tier,
        ResidencyPrecisionTier::VramLow
    );

    // Deterministic tie-breaking: lower tier wins equal-score ties on same item,
    // earlier item stays resident when later item ties, and unused capacity is not wasted.
    let tied = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 3,
            unit_bytes: UNIT_BYTES,
            allow_cold: true,
        },
        &[
            KnapsackExpertCandidate {
                id: ExpertId {
                    layer: 1,
                    expert: 0,
                },
                routing_weight_q16: 1_000,
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 2, 50),
                    opt(ResidencyPrecisionTier::VramHigh, 3, 50),
                    None,
                ],
            },
            KnapsackExpertCandidate {
                id: ExpertId {
                    layer: 0,
                    expert: 2,
                },
                routing_weight_q16: 1_000,
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 2, 50),
                    opt(ResidencyPrecisionTier::VramHigh, 3, 50),
                    None,
                ],
            },
            KnapsackExpertCandidate {
                id: ExpertId {
                    layer: 0,
                    expert: 0,
                },
                routing_weight_q16: 0,
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 1, 999),
                    opt(ResidencyPrecisionTier::VramHigh, 2, 999),
                    None,
                ],
            },
        ],
    )
    .expect("deterministic tie-breaking");
    assert_eq!(tied.used_units, 2);
    assert_eq!(tied.total_weighted_score, 50_000);
    assert_eq!(tied.assignments[0].tier, ResidencyPrecisionTier::Cold);
    assert_eq!(tied.assignments[1].tier, ResidencyPrecisionTier::VramLow);
    assert_eq!(tied.assignments[2].tier, ResidencyPrecisionTier::Cold);

    // Empty candidates and zero capacity.
    let empty = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 4,
            unit_bytes: UNIT_BYTES,
            allow_cold: false,
        },
        &[],
    )
    .expect("empty candidates");
    assert_eq!(empty.assignments.len(), 0);
    assert_eq!(empty.used_units, 0);
    assert_eq!(empty.used_bytes, 0);
    assert_eq!(empty.total_weighted_score, 0);

    let zero_cap_cold = plan_mixed_precision_knapsack(
        &KnapsackBudget {
            capacity_units: 0,
            unit_bytes: UNIT_BYTES,
            allow_cold: true,
        },
        &pair[..1],
    )
    .expect("zero capacity with allow_cold=true");
    assert_eq!(zero_cap_cold.used_units, 0);
    assert_eq!(
        zero_cap_cold.assignments[0].tier,
        ResidencyPrecisionTier::Cold
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 0,
                unit_bytes: UNIT_BYTES,
                allow_cold: false,
            },
            &pair[..1],
        ),
        Err(MoePlanError::KnapsackInfeasible)
    );

    // Allocation safety bound: MAX_KNAPSACK_CELLS guard rejects oversized DP tables without OOM.
    assert_eq!(MAX_KNAPSACK_CELLS, 64 * 1024 * 1024);
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: (MAX_KNAPSACK_CELLS as u32),
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &pair[..1],
        ),
        Err(MoePlanError::KnapsackTooLarge)
    );

    // Negative controls: unaligned unit_bytes, duplicate ExpertId, empty options, Cold option,
    // zero size_units, misordered tiers, decreasing size_units.
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: 0,
                allow_cold: true,
            },
            &pair,
        ),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: 4097,
                allow_cold: true,
            },
            &pair,
        ),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[pair[0], pair[0]],
        ),
        Err(MoePlanError::DuplicateExpertEntry)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [None, None, None],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [opt(ResidencyPrecisionTier::Cold, 1, 10), None, None],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [opt(ResidencyPrecisionTier::VramLow, 0, 10), None, None],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [
                    opt(ResidencyPrecisionTier::VramHigh, 2, 50),
                    opt(ResidencyPrecisionTier::VramMid, 3, 60),
                    None,
                ],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 1, 10),
                    opt(ResidencyPrecisionTier::VramLow, 2, 20),
                    None,
                ],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
    assert_eq!(
        plan_mixed_precision_knapsack(
            &KnapsackBudget {
                capacity_units: 4,
                unit_bytes: UNIT_BYTES,
                allow_cold: true,
            },
            &[KnapsackExpertCandidate {
                resident_options: [
                    opt(ResidencyPrecisionTier::VramLow, 3, 50),
                    opt(ResidencyPrecisionTier::VramMid, 2, 60),
                    None,
                ],
                ..pair[0]
            }],
        ),
        Err(MoePlanError::InvalidKnapsackOption)
    );
}

#[test]
fn moe_mixed_precision_knapsack_bruteforce_oracle() {
    use nomos_core::dataplane::{
        ExpertId, KnapsackBudget, KnapsackExpertCandidate, KnapsackTierOption, MoePlanError,
        ResidencyPrecisionTier, plan_mixed_precision_knapsack,
    };

    const UNIT_BYTES: u64 = 65_536;

    // Deterministic xorshift64 PRNG for reproducible independent brute-force verification.
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };

    for instance in 0..12_u32 {
        let n = (3 + (instance % 5)) as usize; // 3..=7 experts
        let allow_cold = (instance % 2) == 0;
        let mut candidates = Vec::with_capacity(n);
        for i in 0..n {
            let low_u = 1 + (next_u64() % 3) as u32;
            let mid_u = low_u + (next_u64() % 3) as u32;
            let high_u = mid_u + (next_u64() % 3) as u32;
            let low_g = (next_u64() % 40) * 10;
            let mid_g = low_g + (next_u64() % 40) * 10;
            let high_g = mid_g + (next_u64() % 40) * 10;
            let weight = if instance % 3 == 0 {
                u16::MAX
            } else {
                (next_u64() % 4) as u16 * 5_000
            };
            candidates.push(KnapsackExpertCandidate {
                id: ExpertId {
                    layer: (i / 3) as u16,
                    expert: (i % 3) as u16,
                },
                routing_weight_q16: weight,
                resident_options: [
                    Some(KnapsackTierOption {
                        tier: ResidencyPrecisionTier::VramLow,
                        size_units: low_u,
                        gain_micro_nats: low_g,
                    }),
                    Some(KnapsackTierOption {
                        tier: ResidencyPrecisionTier::VramMid,
                        size_units: mid_u,
                        gain_micro_nats: mid_g,
                    }),
                    Some(KnapsackTierOption {
                        tier: ResidencyPrecisionTier::VramHigh,
                        size_units: high_u,
                        gain_micro_nats: high_g,
                    }),
                ],
            });
        }

        // Choose a tight capacity (including occasionally infeasible when allow_cold = false).
        let capacity_units = (next_u64() % (n as u64 * 4 + 2)) as u32;
        let budget = KnapsackBudget {
            capacity_units,
            unit_bytes: UNIT_BYTES,
            allow_cold,
        };

        // Independent brute-force enumerator over all assignments.
        let mut best_feasible: Option<(u128, u32)> = None;
        let choices_per_item: usize = if allow_cold { 4 } else { 3 };
        let total_combos = choices_per_item.pow(n as u32);
        for mut mask in 0..total_combos {
            let mut used = 0_u32;
            let mut score = 0_u128;
            for c in &candidates {
                let pick = mask % choices_per_item;
                mask /= choices_per_item;
                let (u, g) = if allow_cold {
                    match pick {
                        0 => (0, 0),
                        k => {
                            let opt = c.resident_options[k - 1].expect("present");
                            (opt.size_units, opt.gain_micro_nats)
                        }
                    }
                } else {
                    let opt = c.resident_options[pick].expect("present");
                    (opt.size_units, opt.gain_micro_nats)
                };
                used += u;
                score += u128::from(c.routing_weight_q16) * u128::from(g);
            }
            if used <= capacity_units {
                best_feasible = match best_feasible {
                    None => Some((score, used)),
                    Some((bs, bu)) if score > bs || (score == bs && used < bu) => {
                        Some((score, used))
                    }
                    other => other,
                };
            }
        }

        let got = plan_mixed_precision_knapsack(&budget, &candidates);
        match best_feasible {
            None => assert_eq!(got, Err(MoePlanError::KnapsackInfeasible)),
            Some((exp_score, exp_min_units)) => {
                let plan = got.expect("feasible knapsack instance");
                assert_eq!(plan.total_weighted_score, exp_score);
                assert_eq!(plan.used_units, exp_min_units);
                assert_eq!(plan.used_bytes, u64::from(exp_min_units) * UNIT_BYTES);
                assert_eq!(plan.assignments.len(), n);
                let sum_units: u32 = plan.assignments.iter().map(|a| a.size_units).sum();
                let sum_score: u128 = plan.assignments.iter().map(|a| a.weighted_score).sum();
                assert_eq!(sum_units, exp_min_units);
                assert_eq!(sum_score, exp_score);
                if !allow_cold {
                    for a in &plan.assignments {
                        assert_ne!(a.tier, ResidencyPrecisionTier::Cold);
                    }
                }
                // Reversed input order must yield identical plan.
                let mut rev = candidates.clone();
                rev.reverse();
                assert_eq!(plan_mixed_precision_knapsack(&budget, &rev), Ok(plan));
            }
        }
    }
}

#[test]
fn moe_cold_skip_policy_variants_oracle() {
    use nomos_core::dataplane::{
        ColdSkipPlan, ColdSkipPolicy, ExpertId, ExpertTier, GATE_WEIGHT_BPS_SCALE, MoePlanError,
        RoutedExpert, apply_cold_skip_policy,
    };

    let e0 = ExpertId {
        layer: 2,
        expert: 0,
    };
    let e1 = ExpertId {
        layer: 2,
        expert: 1,
    };
    let e2 = ExpertId {
        layer: 2,
        expert: 2,
    };
    let e3 = ExpertId {
        layer: 2,
        expert: 3,
    };
    let sub_wrong_layer = ExpertId {
        layer: 9,
        expert: 0,
    };
    let sub_a = ExpertId {
        layer: 2,
        expert: 10,
    };
    let sub_b = ExpertId {
        layer: 2,
        expert: 11,
    };

    let routed = [
        // VRAM-resident with weight 500 < tau(2000): MUST execute under every policy.
        RoutedExpert {
            id: e0,
            tier: ExpertTier::VramResident,
            gate_weight_bps: 500,
        },
        // Cold with weight 1999 < tau(2000): skipped.
        RoutedExpert {
            id: e1,
            tier: ExpertTier::HostPinnedArena,
            gate_weight_bps: 1_999,
        },
        // Cold with weight 2000 == tau(2000): executes.
        RoutedExpert {
            id: e2,
            tier: ExpertTier::NvmePaged,
            gate_weight_bps: 2_000,
        },
        // Cold with weight 1000 < tau(2000): skipped.
        RoutedExpert {
            id: e3,
            tier: ExpertTier::NvmePaged,
            gate_weight_bps: 1_000,
        },
    ];

    // 1. Drop: preserves surviving weights untouched.
    let dropped =
        apply_cold_skip_policy(ColdSkipPolicy::Drop, &routed, 2_000, &[sub_a]).expect("drop plan");
    assert_eq!(
        dropped,
        ColdSkipPlan {
            active: vec![routed[0], routed[2]],
            skipped: vec![e1, e3],
            substituted_count: 0,
        }
    );

    // 2. Renormalize (SM-DATAPLANE-008): largest-remainder apportionment to exact 10_000 bps.
    let renorm_equal = apply_cold_skip_policy(
        ColdSkipPolicy::Renormalize,
        &[
            RoutedExpert {
                id: ExpertId {
                    layer: 0,
                    expert: 2,
                },
                tier: ExpertTier::VramResident,
                gate_weight_bps: 3_000,
            },
            RoutedExpert {
                id: ExpertId {
                    layer: 0,
                    expert: 0,
                },
                tier: ExpertTier::VramResident,
                gate_weight_bps: 3_000,
            },
            RoutedExpert {
                id: ExpertId {
                    layer: 0,
                    expert: 1,
                },
                tier: ExpertTier::VramResident,
                gate_weight_bps: 3_000,
            },
            RoutedExpert {
                id: ExpertId {
                    layer: 0,
                    expert: 9,
                },
                tier: ExpertTier::NvmePaged,
                gate_weight_bps: 1_000,
            },
        ],
        2_000,
        &[],
    )
    .expect("renormalize equal remainders");
    assert_eq!(
        renorm_equal.skipped,
        vec![ExpertId {
            layer: 0,
            expert: 9
        }]
    );
    assert_eq!(renorm_equal.substituted_count, 0);
    // Ascending ExpertId tie-breaking gives the +1 remainder to (0, 0).
    assert_eq!(renorm_equal.active[0].gate_weight_bps, 3_333);
    assert_eq!(renorm_equal.active[1].gate_weight_bps, 3_334);
    assert_eq!(renorm_equal.active[2].gate_weight_bps, 3_333);
    let sum_bps: u16 = renorm_equal.active.iter().map(|e| e.gate_weight_bps).sum();
    assert_eq!(sum_bps, GATE_WEIGHT_BPS_SCALE);

    // Renormalize when all surviving weights are zero does not divide by zero.
    let renorm_zero = apply_cold_skip_policy(
        ColdSkipPolicy::Renormalize,
        &[RoutedExpert {
            id: e0,
            tier: ExpertTier::VramResident,
            gate_weight_bps: 0,
        }],
        2_000,
        &[],
    )
    .expect("renormalize zero weight");
    assert_eq!(renorm_zero.active[0].gate_weight_bps, 0);

    // 3. RankSubstitute: replaces skipped cold experts in rank order, skipping cross-layer IDs,
    // already-active IDs, routed cold IDs (e1, e3), and duplicate substitute IDs.
    let substituted = apply_cold_skip_policy(
        ColdSkipPolicy::RankSubstitute,
        &routed,
        2_000,
        &[sub_wrong_layer, e0, e1, e3, sub_a, sub_a],
    )
    .expect("rank substitute plan");
    assert_eq!(substituted.skipped, vec![e1, e3]);
    assert_eq!(substituted.substituted_count, 1);
    assert_eq!(
        substituted.active,
        vec![
            routed[0],
            RoutedExpert {
                id: sub_a,
                tier: ExpertTier::VramResident,
                gate_weight_bps: 1_999,
            },
            routed[2],
        ]
    );
    // When two distinct same-layer substitutes exist, both skipped cold experts are replaced in order.
    let substituted_both = apply_cold_skip_policy(
        ColdSkipPolicy::RankSubstitute,
        &routed,
        2_000,
        &[sub_wrong_layer, sub_a, sub_b],
    )
    .expect("rank substitute both");
    assert_eq!(substituted_both.substituted_count, 2);
    assert_eq!(substituted_both.active[1].id, sub_a);
    assert_eq!(substituted_both.active[3].id, sub_b);
    assert_eq!(substituted_both.active[3].gate_weight_bps, 1_000);

    // Negative controls: duplicate routed expert, out-of-range tau or gate weight.
    assert_eq!(
        apply_cold_skip_policy(ColdSkipPolicy::Drop, &[routed[0], routed[0]], 2_000, &[]),
        Err(MoePlanError::DuplicateExpertEntry)
    );
    assert_eq!(
        apply_cold_skip_policy(
            ColdSkipPolicy::Drop,
            &routed[..1],
            GATE_WEIGHT_BPS_SCALE + 1,
            &[],
        ),
        Err(MoePlanError::GateWeightOutOfRange)
    );
    assert_eq!(
        apply_cold_skip_policy(
            ColdSkipPolicy::Drop,
            &[RoutedExpert {
                id: e0,
                tier: ExpertTier::VramResident,
                gate_weight_bps: GATE_WEIGHT_BPS_SCALE + 1,
            }],
            2_000,
            &[],
        ),
        Err(MoePlanError::GateWeightOutOfRange)
    );
}

#[test]
fn moe_lookahead_io_admission_oracle() {
    use nomos_core::dataplane::{
        DEFAULT_IO_UTILIZATION_CAP_BPS, GATE_WEIGHT_BPS_SCALE, LookaheadAdmissionDecision,
        LookaheadAdmissionInput, MILLI_SCALE, MoePlanError, admit_lookahead_prefetch,
    };

    const PARCEL_1MIB: u64 = 1_048_576; // 256 * 4096

    // Exact 0.70 boundary with fractional miss rate (3.700 misses/token = 3_700 milli-misses):
    // 3.7 * 1_048_576 * 100 = 387_973_120 B/s == 0.70 * 554_247_314.285...
    // Use exact integer multiple: 3.500 misses/token * 1_048_576 * 100 = 367_001_600 B/s
    // == 0.70 * 524_288_000 B/s. Recall 8500 == min 8500 -> Admit.
    let base = LookaheadAdmissionInput {
        expected_misses_milli_per_token: 3_500,
        parcel_bytes_4k: PARCEL_1MIB,
        tok_per_sec: 100,
        nvme_bw_bytes_per_sec: 524_288_000,
        max_io_utilization_bps: DEFAULT_IO_UTILIZATION_CAP_BPS,
        observed_recall_bps: 8_500,
        min_recall_bps: 8_500,
    };
    assert_eq!(DEFAULT_IO_UTILIZATION_CAP_BPS, 7_000);
    assert_eq!(MILLI_SCALE, 1_000);
    assert_eq!(
        admit_lookahead_prefetch(&base),
        Ok(LookaheadAdmissionDecision::Admit {
            required_bw_bytes_per_sec: 367_001_600,
            allowed_bw_bytes_per_sec: 367_001_600,
        })
    );

    // Fractional boundary: 3.501 misses/token (3_501 milli-misses) MUST fail closed
    // (flooring to 3 would falsely admit!).
    let fractional_over = LookaheadAdmissionInput {
        expected_misses_milli_per_token: 3_501,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&fractional_over),
        Ok(LookaheadAdmissionDecision::DenyIoBudgetExceeded {
            required_bw_bytes_per_sec: 367_106_458,
            allowed_bw_bytes_per_sec: 367_001_600,
        })
    );

    // Sub-unit fractional miss rate (0.600 misses/token = 600 milli-misses):
    // 0.6 * 1_048_576 * 100 = 62_914_560 B/s; at 100_000_000 B/s * 0.70 = 70_000_000 B/s -> Admit.
    let sub_unit = LookaheadAdmissionInput {
        expected_misses_milli_per_token: 600,
        nvme_bw_bytes_per_sec: 100_000_000,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&sub_unit),
        Ok(LookaheadAdmissionDecision::Admit {
            required_bw_bytes_per_sec: 62_914_560,
            allowed_bw_bytes_per_sec: 70_000_000,
        })
    );

    // 1 byte/s less NVMe bandwidth exceeds the 0.70 ceiling while staying far below 1.00
    // (catches SM-DATAPLANE-009).
    let over_budget = LookaheadAdmissionInput {
        nvme_bw_bytes_per_sec: 524_287_999,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&over_budget),
        Ok(LookaheadAdmissionDecision::DenyIoBudgetExceeded {
            required_bw_bytes_per_sec: 367_001_600,
            allowed_bw_bytes_per_sec: 367_001_599,
        })
    );

    // Recall strictly below min_recall_bps fails closed with DenyRecallBelowGate.
    let low_recall = LookaheadAdmissionInput {
        observed_recall_bps: 8_499,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&low_recall),
        Ok(LookaheadAdmissionDecision::DenyRecallBelowGate {
            observed_recall_bps: 8_499,
            min_recall_bps: 8_500,
        })
    );

    // Precedence: when both I/O budget and recall fail, I/O budget denial takes precedence.
    let both_fail = LookaheadAdmissionInput {
        nvme_bw_bytes_per_sec: 524_287_999,
        observed_recall_bps: 5_000,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&both_fail),
        Ok(LookaheadAdmissionDecision::DenyIoBudgetExceeded {
            required_bw_bytes_per_sec: 367_001_600,
            allowed_bw_bytes_per_sec: 367_001_599,
        })
    );

    // Zero misses always satisfies I/O budget.
    let zero_misses = LookaheadAdmissionInput {
        expected_misses_milli_per_token: 0,
        ..base
    };
    assert_eq!(
        admit_lookahead_prefetch(&zero_misses),
        Ok(LookaheadAdmissionDecision::Admit {
            required_bw_bytes_per_sec: 0,
            allowed_bw_bytes_per_sec: 367_001_600,
        })
    );

    // Negative controls.
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            parcel_bytes_4k: 0,
            ..base
        }),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            parcel_bytes_4k: 4097,
            ..base
        }),
        Err(MoePlanError::ZeroOrUnalignedExpertParcel)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            tok_per_sec: 0,
            ..base
        }),
        Err(MoePlanError::ZeroBatchOrBandwidth)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            nvme_bw_bytes_per_sec: 0,
            ..base
        }),
        Err(MoePlanError::ZeroBatchOrBandwidth)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            max_io_utilization_bps: 0,
            ..base
        }),
        Err(MoePlanError::InvalidIoUtilizationCap)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            max_io_utilization_bps: GATE_WEIGHT_BPS_SCALE + 1,
            ..base
        }),
        Err(MoePlanError::InvalidIoUtilizationCap)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            observed_recall_bps: GATE_WEIGHT_BPS_SCALE + 1,
            ..base
        }),
        Err(MoePlanError::InvalidRecallGate)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            min_recall_bps: GATE_WEIGHT_BPS_SCALE + 1,
            ..base
        }),
        Err(MoePlanError::InvalidRecallGate)
    );
    assert_eq!(
        admit_lookahead_prefetch(&LookaheadAdmissionInput {
            expected_misses_milli_per_token: u64::MAX,
            parcel_bytes_4k: u64::MAX - 4095,
            tok_per_sec: u64::MAX,
            ..base
        }),
        Err(MoePlanError::ArithmeticOverflow)
    );
}

#[test]
fn three_pipe_expert_placement_admission_oracle() {
    use nomos_core::dataplane::{
        THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES, THREE_PIPE_NVME_ALIGN_BYTES,
        ThreePipeAdmissionError, ThreePipeBudget, ThreePipeExpertPlacement,
        admit_three_pipe_experts,
    };

    const MIB: u64 = 1_024 * 1_024;
    assert_eq!(THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES, 256 * MIB);
    assert_eq!(THREE_PIPE_NVME_ALIGN_BYTES, 4_096);

    let budget = ThreePipeBudget {
        t0_vram_budget_bytes: 4_096 * MIB,
        t0_min_vram_headroom_bytes: THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES,
        t1_ram_budget_bytes: 7_270 * MIB,
        t1_os_headroom_bytes: 1_024 * MIB,
        t2_nvme_budget_bytes: 64 * 1_024 * MIB,
    };
    let placement = ThreePipeExpertPlacement {
        num_moe_layers: 40,
        total_experts_per_layer: 256,
        t0_vram_experts: 48,
        t1_ram_experts: 96,
        t2_nvme_experts: 112,
        t0_trunk_bytes: 1_500 * MIB,
        t0_mtp_bytes: 256 * MIB,
        t0_state_bytes: 128 * MIB,
        t0_kv_bytes: 256 * MIB,
        t0_expert_bytes: 768 * 1_024,
        t1_expert_bytes: MIB,
        t2_nvme_slab_bytes_per_expert: MIB,
        t2_nvme_slab_offset_bytes: 4_096,
    };

    // 1. Canonical g15-01 40-layer 48/96/112 three-pipe placement passes both free fn and method.
    let plan = admit_three_pipe_experts(&budget, &placement).expect("canonical 3-pipe admitted");
    assert_eq!(placement.admit(&budget), Ok(plan));
    assert_eq!(plan.total_experts_per_layer, 256);
    assert_eq!(plan.total_experts, 10_240);
    // T0 used: 1500 + 256 + 128 + 256 + 40*48*(0.75 MiB) = 2140 + 1440 = 3580 MiB.
    assert_eq!(plan.t0_vram_used_bytes, 3_580 * MIB);
    assert_eq!(plan.t0_vram_free_bytes, 516 * MIB);
    assert!(plan.t0_vram_free_bytes >= THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES);
    // T1 used: 40 * 96 * 1 MiB = 3840 MiB; usable = 6246 MiB; free = 2406 MiB.
    assert_eq!(plan.t1_ram_used_bytes, 3_840 * MIB);
    assert_eq!(plan.t1_ram_free_bytes, 2_406 * MIB);
    // T2 used: 40 * 112 * 1 MiB = 4480 MiB; free = 61056 MiB.
    assert_eq!(plan.t2_nvme_used_bytes, 4_480 * MIB);
    assert_eq!(plan.t2_nvme_free_bytes, 61_056 * MIB);

    // 2. Partition conservation: t0 + t1 + t2 must equal total_experts_per_layer exactly.
    assert_eq!(
        admit_three_pipe_experts(
            &budget,
            &ThreePipeExpertPlacement {
                t2_nvme_experts: 111,
                ..placement
            }
        ),
        Err(ThreePipeAdmissionError::ExpertPartitionMismatch {
            partitioned_experts: 255,
            total_experts_per_layer: 256,
        })
    );
    assert_eq!(
        admit_three_pipe_experts(
            &budget,
            &ThreePipeExpertPlacement {
                t2_nvme_experts: 113,
                ..placement
            }
        ),
        Err(ThreePipeAdmissionError::ExpertPartitionMismatch {
            partitioned_experts: 257,
            total_experts_per_layer: 256,
        })
    );

    // 3. Exact 256 MiB Tier 0 VRAM headroom reserve boundary:
    //    3840 MiB used (256 MiB free) passes; 3840 MiB + 1 B (256 MiB - 1 B free) fails.
    let exact_t0 = ThreePipeExpertPlacement {
        t0_kv_bytes: 516 * MIB,
        ..placement
    };
    let exact_t0_plan = admit_three_pipe_experts(&budget, &exact_t0).expect("exact 256 MiB free");
    assert_eq!(exact_t0_plan.t0_vram_used_bytes, 3_840 * MIB);
    assert_eq!(
        exact_t0_plan.t0_vram_free_bytes,
        THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES
    );

    let over_t0 = ThreePipeExpertPlacement {
        t0_kv_bytes: 516 * MIB + 1,
        ..placement
    };
    assert_eq!(
        admit_three_pipe_experts(&budget, &over_t0),
        Err(ThreePipeAdmissionError::Tier0VramHeadroomInsufficient {
            required_bytes: 3_840 * MIB + 1,
            usable_budget_bytes: 3_840 * MIB,
        })
    );

    // Stricter custom reserve (512 MiB) is honored; reserve < 256 MiB is rejected as InvalidBudget.
    let stricter_budget = ThreePipeBudget {
        t0_min_vram_headroom_bytes: 512 * MIB,
        ..budget
    };
    let stricter_plan = admit_three_pipe_experts(&stricter_budget, &placement)
        .expect("516 MiB free >= 512 MiB reserve");
    assert_eq!(stricter_plan.t0_vram_free_bytes, 516 * MIB);
    assert_eq!(
        admit_three_pipe_experts(&stricter_budget, &exact_t0),
        Err(ThreePipeAdmissionError::Tier0VramHeadroomInsufficient {
            required_bytes: 3_840 * MIB,
            usable_budget_bytes: 3_584 * MIB,
        })
    );

    // 4. Tier 1 host RAM exact boundary passes; +1 byte fails closed.
    let exact_t1_budget = ThreePipeBudget {
        t1_ram_budget_bytes: 3_840 * MIB + 1_024 * MIB,
        ..budget
    };
    let exact_t1_plan =
        admit_three_pipe_experts(&exact_t1_budget, &placement).expect("exact T1 RAM boundary");
    assert_eq!(exact_t1_plan.t1_ram_free_bytes, 0);

    let over_t1_budget = ThreePipeBudget {
        t1_ram_budget_bytes: 3_840 * MIB + 1_024 * MIB - 1,
        ..budget
    };
    assert_eq!(
        admit_three_pipe_experts(&over_t1_budget, &placement),
        Err(ThreePipeAdmissionError::Tier1RamExceeded {
            required_bytes: 3_840 * MIB,
            usable_budget_bytes: 3_840 * MIB - 1,
        })
    );

    // 5. Tier 2 NVMe 4 KiB O_DIRECT alignment on slab size and offset.
    for unaligned in [
        ThreePipeExpertPlacement {
            t2_nvme_slab_bytes_per_expert: 4_097,
            ..placement
        },
        ThreePipeExpertPlacement {
            t2_nvme_slab_bytes_per_expert: 0,
            ..placement
        },
        ThreePipeExpertPlacement {
            t2_nvme_slab_offset_bytes: 4_095,
            ..placement
        },
        ThreePipeExpertPlacement {
            t0_vram_experts: 160,
            t1_ram_experts: 96,
            t2_nvme_experts: 0,
            t0_expert_bytes: 4_096,
            t2_nvme_slab_bytes_per_expert: 4_095,
            ..placement
        },
    ] {
        assert_eq!(
            admit_three_pipe_experts(&budget, &unaligned),
            Err(ThreePipeAdmissionError::UnalignedTier2NvmeSlab)
        );
    }

    // 6. Tier 2 NVMe exact budget passes; +1 byte short fails closed.
    let exact_t2_budget = ThreePipeBudget {
        t2_nvme_budget_bytes: 4_480 * MIB,
        ..budget
    };
    let exact_t2_plan =
        admit_three_pipe_experts(&exact_t2_budget, &placement).expect("exact T2 NVMe boundary");
    assert_eq!(exact_t2_plan.t2_nvme_free_bytes, 0);

    let over_t2_budget = ThreePipeBudget {
        t2_nvme_budget_bytes: 4_480 * MIB - 1,
        ..budget
    };
    assert_eq!(
        admit_three_pipe_experts(&over_t2_budget, &placement),
        Err(ThreePipeAdmissionError::Tier2NvmeExceeded {
            required_bytes: 4_480 * MIB,
            budget_bytes: 4_480 * MIB - 1,
        })
    );

    // 7. Zero-count tiers allow zero per-expert byte size cleanly.
    let zero_t2 = ThreePipeExpertPlacement {
        t0_vram_experts: 0,
        t1_ram_experts: 256,
        t2_nvme_experts: 0,
        t0_expert_bytes: 0,
        t1_expert_bytes: 256 * 1_024,
        t2_nvme_slab_bytes_per_expert: 0,
        t2_nvme_slab_offset_bytes: 0,
        ..placement
    };
    let zero_t2_plan = admit_three_pipe_experts(&budget, &zero_t2).expect("zero T0/T2 admitted");
    assert_eq!(zero_t2_plan.t0_vram_used_bytes, 2_140 * MIB);
    assert_eq!(zero_t2_plan.t2_nvme_used_bytes, 0);

    // 8. Invalid budgets and placements fail closed.
    for bad_budget in [
        ThreePipeBudget {
            t0_vram_budget_bytes: 0,
            ..budget
        },
        ThreePipeBudget {
            t0_min_vram_headroom_bytes: THREE_PIPE_MIN_T0_VRAM_HEADROOM_BYTES - 1,
            ..budget
        },
        ThreePipeBudget {
            t0_min_vram_headroom_bytes: budget.t0_vram_budget_bytes + 1,
            ..budget
        },
        ThreePipeBudget {
            t1_ram_budget_bytes: 0,
            ..budget
        },
        ThreePipeBudget {
            t1_os_headroom_bytes: budget.t1_ram_budget_bytes + 1,
            ..budget
        },
        ThreePipeBudget {
            t2_nvme_budget_bytes: 0,
            ..budget
        },
    ] {
        assert_eq!(
            admit_three_pipe_experts(&bad_budget, &placement),
            Err(ThreePipeAdmissionError::InvalidBudget)
        );
    }

    for bad_placement in [
        ThreePipeExpertPlacement {
            num_moe_layers: 0,
            ..placement
        },
        ThreePipeExpertPlacement {
            total_experts_per_layer: 0,
            ..placement
        },
        ThreePipeExpertPlacement {
            t0_expert_bytes: 0,
            ..placement
        },
        ThreePipeExpertPlacement {
            t1_expert_bytes: 0,
            ..placement
        },
    ] {
        assert_eq!(
            admit_three_pipe_experts(&budget, &bad_placement),
            Err(ThreePipeAdmissionError::InvalidPlacement)
        );
    }

    // 9. Checked arithmetic overflow cases.
    for overflow_placement in [
        ThreePipeExpertPlacement {
            t0_trunk_bytes: u64::MAX,
            ..placement
        },
        ThreePipeExpertPlacement {
            t0_expert_bytes: u64::MAX,
            ..placement
        },
        ThreePipeExpertPlacement {
            t1_expert_bytes: u64::MAX,
            ..placement
        },
        ThreePipeExpertPlacement {
            t2_nvme_slab_bytes_per_expert: u64::MAX - (u64::MAX % THREE_PIPE_NVME_ALIGN_BYTES),
            ..placement
        },
    ] {
        assert_eq!(
            admit_three_pipe_experts(&budget, &overflow_placement),
            Err(ThreePipeAdmissionError::ArithmeticOverflow)
        );
    }

    // 10. Display coverage across every ThreePipeAdmissionError variant.
    for err in [
        ThreePipeAdmissionError::InvalidBudget,
        ThreePipeAdmissionError::InvalidPlacement,
        ThreePipeAdmissionError::ExpertPartitionMismatch {
            partitioned_experts: 255,
            total_experts_per_layer: 256,
        },
        ThreePipeAdmissionError::Tier0VramHeadroomInsufficient {
            required_bytes: 4_000 * MIB,
            usable_budget_bytes: 3_840 * MIB,
        },
        ThreePipeAdmissionError::Tier1RamExceeded {
            required_bytes: 7_000 * MIB,
            usable_budget_bytes: 6_246 * MIB,
        },
        ThreePipeAdmissionError::UnalignedTier2NvmeSlab,
        ThreePipeAdmissionError::Tier2NvmeExceeded {
            required_bytes: 70_000 * MIB,
            budget_bytes: 65_536 * MIB,
        },
        ThreePipeAdmissionError::ArithmeticOverflow,
    ] {
        assert!(!format!("{err}").is_empty());
    }
}
