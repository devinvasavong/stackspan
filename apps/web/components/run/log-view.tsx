import type { LogLine } from "@/lib/types";

const levelLabel = { info: "Info", warn: "Warning", plan: "Plan", error: "Error" } as const;

export function LogView({ lines }: { lines: LogLine[] }) {
  const count = (level: LogLine["level"]) => lines.filter((l) => l.level === level).length;
  const summary = (["plan", "warn", "error"] as const)
    .filter((level) => count(level) > 0)
    .map((level) => `${count(level)} ${levelLabel[level].toLowerCase()}${count(level) > 1 && level !== "plan" ? "s" : ""}`);

  return (
    <div className="log">
      <div className="log-toolbar">
        <span>{lines.length} lines</span>
        {summary.length > 0 && <span>{summary.join(" · ")}</span>}
      </div>
      <div className="log-scroll" role="region" aria-label="Decision log" tabIndex={0}>
        <table className="log-table">
          <thead className="visually-hidden">
            <tr>
              <th scope="col">Time</th>
              <th scope="col">Level</th>
              <th scope="col">Source</th>
              <th scope="col">Message</th>
            </tr>
          </thead>
          <tbody>
            {lines.map((line) => (
              <tr key={line.at} className={`log-${line.level}`}>
                <td className="log-time">{line.at}</td>
                <td className="log-level">{line.level === "info" ? "" : levelLabel[line.level]}</td>
                <td className="log-source">{line.source}</td>
                <td className="log-message">{line.message}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
