"use client";

import { useCallback, useEffect, useMemo, useState } from "react";
import { IconDatabase, IconRefresh, IconSearch } from "@/components/icons";
import { PageHeader } from "@/components/ui/page-header";
import { apiUrl } from "@/lib/routes";

type TableSummary = {
  name: string;
  status: string | null;
  item_count: number | null;
  size_bytes: number | null;
};

type EmulatorSnapshot = {
  connected: boolean;
  endpoint: string;
  account_id: string;
  region: string;
  table_count: number;
  truncated: boolean;
  tables: TableSummary[];
};

type TableItems = {
  table_name: string;
  count: number;
  scanned_count: number | null;
  has_more: boolean;
  items: Record<string, unknown>[];
};

type ApiError = { message?: string };

async function responseError(response: Response) {
  const body = (await response.json().catch(() => null)) as ApiError | null;
  return body?.message ?? `Request failed (${response.status}).`;
}

function formatBytes(bytes: number | null) {
  if (bytes === null) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function EmulatorExplorer() {
  const [snapshot, setSnapshot] = useState<EmulatorSnapshot | null>(null);
  const [snapshotState, setSnapshotState] = useState<"loading" | "ready" | "error">("loading");
  const [snapshotError, setSnapshotError] = useState("");
  const [refreshing, setRefreshing] = useState(false);
  const [selectedTable, setSelectedTable] = useState("");
  const [itemReloadToken, setItemReloadToken] = useState(0);
  const [itemPage, setItemPage] = useState<TableItems | null>(null);
  const [itemsState, setItemsState] = useState<"idle" | "loading" | "ready" | "error">("idle");
  const [itemsError, setItemsError] = useState("");
  const [tableFilter, setTableFilter] = useState("");
  const [itemFilter, setItemFilter] = useState("");

  const loadSnapshot = useCallback(async (signal?: AbortSignal, refresh = false) => {
    if (refresh) {
      setRefreshing(true);
      setItemReloadToken((token) => token + 1);
    } else {
      setSnapshotState("loading");
    }
    setSnapshotError("");
    try {
      const response = await fetch(apiUrl("emulator"), { cache: "no-store", signal });
      if (!response.ok) throw new Error(await responseError(response));
      const data = (await response.json()) as EmulatorSnapshot;
      setSnapshot(data);
      setSnapshotState("ready");
      setSelectedTable((current) =>
        data.tables.some((table) => table.name === current) ? current : (data.tables[0]?.name ?? ""),
      );
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      setSnapshotError(error instanceof Error ? error.message : "Could not load emulator status.");
      setSnapshotState("error");
    } finally {
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    void loadSnapshot(controller.signal);
    return () => controller.abort();
  }, [loadSnapshot]);

  useEffect(() => {
    if (!selectedTable) {
      setItemPage(null);
      setItemsState("idle");
      return;
    }
    const controller = new AbortController();
    setItemsState("loading");
    setItemsError("");
    fetch(apiUrl(`emulator/tables/${encodeURIComponent(selectedTable)}/items`), {
      cache: "no-store",
      signal: controller.signal,
    })
      .then(async (response) => {
        if (!response.ok) throw new Error(await responseError(response));
        return (await response.json()) as TableItems;
      })
      .then((data) => {
        setItemPage(data);
        setItemsState("ready");
      })
      .catch((error: unknown) => {
        if (error instanceof DOMException && error.name === "AbortError") return;
        setItemsError(error instanceof Error ? error.message : "Could not read table items.");
        setItemsState("error");
      });
    return () => controller.abort();
  }, [itemReloadToken, selectedTable]);

  useEffect(() => setItemFilter(""), [selectedTable]);

  const filteredTables = useMemo(() => {
    const query = tableFilter.trim().toLowerCase();
    return (snapshot?.tables ?? []).filter((table) => table.name.toLowerCase().includes(query));
  }, [snapshot?.tables, tableFilter]);

  const filteredItems = useMemo(() => {
    const query = itemFilter.trim().toLowerCase();
    return (itemPage?.items ?? []).filter((item) => JSON.stringify(item).toLowerCase().includes(query));
  }, [itemPage?.items, itemFilter]);

  return (
    <div className="emulator-page">
      <PageHeader
        title="AWS Emulator"
        description="Inspect the DynamoDB resources in your local AWS Emulator. Nothing here can write data or reach your AWS account."
        actions={
          <button
            className="button button-secondary"
            type="button"
            disabled={refreshing || snapshotState === "loading"}
            onClick={() => void loadSnapshot(undefined, true)}
          >
            <IconRefresh size={15} />
            {refreshing ? "Refreshing…" : "Refresh"}
          </button>
        }
      />

      {snapshotState === "loading" ? (
        <div className="emulator-connection emulator-loading" role="status">
          <span className="emulator-pulse" aria-hidden="true" />
          <span>Connecting to the local emulator…</span>
        </div>
      ) : snapshotState === "error" ? (
        <section className="emulator-connection emulator-disconnected" aria-labelledby="emulator-connect-title">
          <div className="emulator-connection-icon"><IconDatabase size={19} /></div>
          <div className="emulator-connection-copy">
            <h2 id="emulator-connect-title">Emulator is not connected</h2>
            <p>{snapshotError}</p>
            <p className="emulator-command-hint">
              Start the emulator, then run <code>./scripts/with-local-aws.sh cargo run -p stackspan-api</code> from the project root.
            </p>
          </div>
          <button className="button button-secondary" type="button" onClick={() => void loadSnapshot(undefined, true)}>
            Try again
          </button>
        </section>
      ) : snapshot ? (
        <>
          <section className="emulator-overview" aria-label="Connection details">
            <div className="emulator-connection-state">
              <span className="emulator-live-dot" aria-hidden="true" />
              <div>
                <span className="emulator-overline">Local environment</span>
                <strong>Connected</strong>
              </div>
            </div>
            <div className="emulator-stat">
              <span className="emulator-overline">Endpoint</span>
              <code>{snapshot.endpoint}</code>
            </div>
            <div className="emulator-stat">
              <span className="emulator-overline">Region</span>
              <strong>{snapshot.region}</strong>
            </div>
            <div className="emulator-stat">
              <span className="emulator-overline">Tables</span>
              <strong>{snapshot.truncated ? `${snapshot.table_count}+` : snapshot.table_count}</strong>
            </div>
          </section>

          <div className="emulator-workspace">
            <section className="emulator-panel emulator-table-panel" aria-labelledby="emulator-tables-title">
              <header className="emulator-panel-header">
                <div>
                  <span className="emulator-overline">DynamoDB</span>
                  <h2 id="emulator-tables-title">Tables</h2>
                </div>
                <span className="emulator-count">{snapshot.table_count}</span>
              </header>
              <label className="emulator-search">
                <IconSearch size={15} />
                <span className="visually-hidden">Filter tables</span>
                <input
                  type="search"
                  placeholder="Filter tables"
                  value={tableFilter}
                  onChange={(event) => setTableFilter(event.target.value)}
                />
              </label>
              {filteredTables.length ? (
                <ul className="emulator-table-list">
                  {filteredTables.map((table) => (
                    <li key={table.name}>
                      <button
                        type="button"
                        className="emulator-table-choice"
                        aria-pressed={selectedTable === table.name}
                        onClick={() => setSelectedTable(table.name)}
                      >
                        <IconDatabase size={15} />
                        <span className="emulator-table-name">{table.name}</span>
                        <span className="emulator-table-count">{table.item_count ?? "—"}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <div className="emulator-empty">
                  <span>{snapshot.tables.length ? "No tables match that filter." : "No DynamoDB tables yet."}</span>
                </div>
              )}
              {snapshot.truncated && (
                <p className="emulator-panel-note">Showing the first 50 tables. Add a narrower table name filter.</p>
              )}
            </section>

            <section className="emulator-panel emulator-items-panel" aria-labelledby="emulator-items-title">
              <header className="emulator-panel-header emulator-items-header">
                <div>
                  <span className="emulator-overline">READ-ONLY SCAN · MAX 50 ITEMS</span>
                  <h2 id="emulator-items-title" className="emulator-selected-name">
                    {selectedTable || "Select a table"}
                  </h2>
                </div>
                {itemsState === "ready" && itemPage && (
                  <span className="emulator-count">{itemPage.count} items</span>
                )}
              </header>
              {itemsState === "ready" && itemPage?.items.length ? (
                <>
                  <label className="emulator-search emulator-item-search">
                    <IconSearch size={15} />
                    <span className="visually-hidden">Search items</span>
                    <input
                      type="search"
                      placeholder="Search item attributes"
                      value={itemFilter}
                      onChange={(event) => setItemFilter(event.target.value)}
                    />
                  </label>
                  <div className="emulator-items">
                    {filteredItems.map((item, index) => {
                      const preview = Object.entries(item)
                        .slice(0, 3)
                        .map(([key, value]) => `${key}: ${String(value)}`)
                        .join(" · ");
                      return (
                        <details className="emulator-item" key={`${index}-${JSON.stringify(item)}`}>
                          <summary>
                            <span className="emulator-item-index">{String(index + 1).padStart(2, "0")}</span>
                            <span className="emulator-item-preview">{preview || "Empty item"}</span>
                            <span className="emulator-attribute-count">{Object.keys(item).length} attrs</span>
                          </summary>
                          <pre>{JSON.stringify(item, null, 2)}</pre>
                        </details>
                      );
                    })}
                    {!filteredItems.length && <div className="emulator-empty">No items match that search.</div>}
                  </div>
                  {itemPage.has_more && (
                    <p className="emulator-panel-note">
                      Showing the first {itemPage.count} matching scan results. More items may be available.
                    </p>
                  )}
                </>
              ) : itemsState === "loading" ? (
                <div className="emulator-empty" role="status">
                  <span className="emulator-pulse" aria-hidden="true" />
                  Reading local items…
                </div>
              ) : itemsState === "error" ? (
                <div className="emulator-empty emulator-error">{itemsError}</div>
              ) : itemsState === "ready" ? (
                <div className="emulator-empty">This table is empty.</div>
              ) : (
                <div className="emulator-empty">Choose a table to inspect its local items.</div>
              )}
            </section>
          </div>
          <p className="emulator-safety-note">
            Local sandbox · Dummy account <code>{snapshot.account_id}</code> · This inspector only makes read requests.
            Emulator data is in-memory and disappears when the emulator stops.
          </p>
        </>
      ) : null}
    </div>
  );
}
