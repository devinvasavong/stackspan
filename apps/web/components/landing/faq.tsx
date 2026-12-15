"use client";

import { useState } from "react";

export function Faq({ title, items }: { title: string; items: { question: string; answer: string }[] }) {
  const [open, setOpen] = useState<ReadonlySet<number>>(new Set());
  const allOpen = open.size === items.length;

  return (
    <div className="ln-faq">
      <div className="ln-faq-head">
        <h2 id="faq-title">{title}</h2>
        <button type="button" onClick={() => setOpen(allOpen ? new Set() : new Set(items.keys()))}>
          {allOpen ? "Collapse all" : "Expand all"}
        </button>
      </div>
      {items.map((item, index) => (
        <details
          key={item.question}
          open={open.has(index)}
          onToggle={(event) => {
            const isOpen = event.currentTarget.open;
            setOpen((current) => {
              if (current.has(index) === isOpen) return current;
              const next = new Set(current);
              if (isOpen) next.add(index);
              else next.delete(index);
              return next;
            });
          }}
        >
          <summary>{item.question}</summary>
          <p>{item.answer}</p>
        </details>
      ))}
    </div>
  );
}
