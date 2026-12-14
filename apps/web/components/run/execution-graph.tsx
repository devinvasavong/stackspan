import { nodeStatus } from "@/lib/status";
import type { PlanNode } from "@/lib/types";
import { StatusIcon } from "../ui/status";

const NODE_W = 200;
const NODE_H = 52;
const COL_GAP = 24;
const ROW_GAP = 12;

const originLabel = { policy: "Required", condition: "Condition", agent: "Agent" } as const;

function y(node: PlanNode) {
  return node.row === "center" ? (NODE_H + ROW_GAP) / 2 : node.row * (NODE_H + ROW_GAP);
}
const x = (node: PlanNode) => node.col * (NODE_W + COL_GAP);

/** Plan graph. Nodes render in DOM order (column, then row), so reading order follows execution order. */
export function ExecutionGraph({ nodes, revision }: { nodes: PlanNode[]; revision: number }) {
  const ordered = [...nodes].sort((a, b) => a.col - b.col || y(a) - y(b));
  const cols = Math.max(...nodes.map((n) => n.col)) + 1;
  const width = cols * NODE_W + (cols - 1) * COL_GAP;
  const hasTwoRows = nodes.some((n) => n.row === 1);
  const contentH = hasTwoRows ? NODE_H * 2 + ROW_GAP : NODE_H;
  const height = contentH + 16;
  const lane = height - 4;
  const byId = Object.fromEntries(nodes.map((n) => [n.id, n]));

  const edges = nodes.flatMap((target) =>
    target.dependsOn.map((sourceId) => {
      const source = byId[sourceId];
      const x1 = x(source) + NODE_W;
      const y1 = y(source) + NODE_H / 2;
      const x2 = x(target);
      const y2 = y(target) + NODE_H / 2;
      const d =
        target.col - source.col > 1
          ? `M${x1},${y1} C${x1 + 16},${y1} ${x1 + 8},${lane} ${x1 + 24},${lane} L${x2 - 24},${lane} C${x2 - 8},${lane} ${x2 - 16},${y2} ${x2},${y2}`
          : `M${x1},${y1} C${(x1 + x2) / 2},${y1} ${(x1 + x2) / 2},${y2} ${x2},${y2}`;
      const done = source.status === "passed" && target.status !== "queued" && target.status !== "skipped";
      return { key: `${sourceId}>${target.id}`, d, done };
    }),
  );

  return (
    <div className="graph-scroll" role="region" aria-label={`Execution graph, revision ${revision}`} tabIndex={0}>
      <div className="graph" style={{ width, height }}>
        <svg className="graph-edges" width={width} height={height} aria-hidden="true" focusable="false">
          {edges.map((edge) => (
            <path key={edge.key} d={edge.d} className={edge.done ? "edge edge-done" : "edge"} />
          ))}
        </svg>
        <ol className="graph-nodes">
          {ordered.map((node) => {
            const status = nodeStatus[node.status];
            const meta = [
              node.origin === "agent" ? `Agent · rev ${node.addedInRevision}` : originLabel[node.origin],
              node.duration ?? status.label,
            ];
            return (
              <li
                key={node.id}
                className={`node node-${node.origin} node-${node.status}`}
                style={{ left: x(node), top: y(node), width: NODE_W, height: NODE_H }}
              >
                <StatusIcon tone={status.tone} label={status.label} />
                <span className="node-copy">
                  <span className="node-label">{node.label}</span>
                  <span className="node-meta">{meta.join(" · ")}</span>
                </span>
              </li>
            );
          })}
        </ol>
      </div>
    </div>
  );
}
