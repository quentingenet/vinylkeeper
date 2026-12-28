import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import SpinningNowFiltersFab from "@components/SpinningNow/SpinningNowFiltersFab";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const wait = (ms: number) => {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
};

describe("SpinningNowFiltersFab", () => {
  it("comes one second after the page, out of reach until then", () => {
    const onClick = vi.fn();
    render(<SpinningNowFiltersFab activeCount={0} onClick={onClick} />);

    wait(900);
    expect(screen.queryByRole("button", { name: "Filters" })).not.toBeInTheDocument();

    wait(200);
    fireEvent.click(screen.getByRole("button", { name: "Filters" }));
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it("does not wait again when the filters change", () => {
    const { rerender } = render(<SpinningNowFiltersFab activeCount={0} onClick={vi.fn()} />);
    wait(1100);

    rerender(<SpinningNowFiltersFab activeCount={2} onClick={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Filters (2)" })).toBeInTheDocument();
  });
});
