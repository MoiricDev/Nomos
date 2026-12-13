"""Probe real retrieval with Graphiti's author-supplied embedded DB fixture."""

import pytest

from graphiti_core.edges import EntityEdge
from graphiti_core.ingestion.change_set import EndEdge
from graphiti_core.search.search_config import EdgeSearchConfig, EdgeSearchMethod, SearchConfig
from graphiti_core.search.search_filters import ComparisonOperator, DateFilter, SearchFilters
from tests.ingestion.ingestion_fixtures import T0, T1
from tests.ingestion.test_concurrent_ingestion_falkordblite_int import (
    GROUP,
    admit,
    analyze,
    commit,
    edge,
    graphiti,
    node,
)

pytestmark = pytest.mark.integration


async def test_dates_filter_known_conflicting_facts(graphiti):
    first = await admit(graphiti, "historical-employer")
    second = await admit(graphiti, "corrected-employer")
    old = edge("old", "ana", "acme", "Ana works at Acme Corporation", valid_at=T0)
    current = edge("current", "ana", "bolt", "Ana works at Bolt Systems", valid_at=T1)
    initial = await analyze(
        graphiti,
        first,
        create_nodes=[node("ana", "Ana"), node("acme", "Acme Corporation")],
        create_edges=[old],
    )
    replacement = await analyze(
        graphiti,
        second,
        create_nodes=[node("bolt", "Bolt Systems")],
        create_edges=[current],
        seen_invalidation_candidates={"current": ["old"]},
        operations=[EndEdge(edge_uuid="old", invalid_at=T1, expired_at=T1, only_if_open=False)],
    )
    await commit(graphiti, first, initial)
    second_result = await commit(graphiti, second, replacement)
    assert second_result.report["repair.llm_calls"] == 0

    stored = {
        item.uuid: (item.valid_at, item.invalid_at)
        for item in await EntityEdge.get_by_group_ids(graphiti.driver, [GROUP])
    }
    assert stored == {"old": (T0, T1), "current": (T1, None)}

    config = SearchConfig(edge_config=EdgeSearchConfig(search_methods=[EdgeSearchMethod.bm25]))

    async def found(filters=None):
        result = await graphiti.search_(
            "Ana works", config=config, group_ids=[GROUP], search_filter=filters
        )
        return {item.uuid for item in result.edges}

    def effective_at(date):
        return SearchFilters(
            valid_at=[[DateFilter(date=date, comparison_operator=ComparisonOperator.less_than_equal)]],
            invalid_at=[
                [DateFilter(date=date, comparison_operator=ComparisonOperator.greater_than)],
                [DateFilter(comparison_operator=ComparisonOperator.is_null)],
            ],
        )

    assert await found() == {"old", "current"}
    assert await found(effective_at(T0)) == {"old"}
    assert await found(effective_at(T1)) == {"current"}
