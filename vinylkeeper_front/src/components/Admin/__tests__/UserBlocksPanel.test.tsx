import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import UserBlocksPanel from "@components/Admin/UserBlocksPanel";

const admin = vi.hoisted(() => ({ getUserBlocks: vi.fn() }));
vi.mock("@services/AdminApiService", () => ({ adminApiService: admin }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const renderPanel = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <UserBlocksPanel />
    </QueryClientProvider>
  );

describe("UserBlocksPanel", () => {
  it("lists who blocked whom", async () => {
    admin.getUserBlocks.mockResolvedValue([
      { blocker_username: "alice", blocked_username: "bob", blocked_at: "2026-12-30T10:00:00Z" },
    ]);
    renderPanel();

    const row = (await screen.findByText("alice")).closest("tr") as HTMLElement;
    expect(within(row).getByText("bob")).toBeInTheDocument();
    expect(screen.getByText("Blocks between members (1)")).toBeInTheDocument();
  });

  it("says when no member blocked another", async () => {
    admin.getUserBlocks.mockResolvedValue([]);
    renderPanel();

    expect(await screen.findByText("No member has blocked another.")).toBeInTheDocument();
  });
});
