import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import TopMembersPanel from "@components/Admin/TopMembersPanel";

const admin = vi.hoisted(() => ({ getTopMembers: vi.fn() }));
vi.mock("@services/AdminApiService", () => ({ adminApiService: admin }));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const renderPanel = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <TopMembersPanel />
    </QueryClientProvider>
  );

describe("TopMembersPanel", () => {
  it("puts three members on the podium, the next ones below", async () => {
    const members = ["ann", "bob", "cat", "dan"].map((username, i) => ({ username, user_uuid: username, score: 40 - i }));
    const none = { total: 0, members: [] };
    admin.getTopMembers.mockResolvedValue({ logins: none, albums: { total: 1234, members }, artists: none, spots: none });
    renderPanel();

    const albums = within(await screen.findByRole("region", { name: "Albums added" }));
    expect(albums.getAllByRole("listitem").map((step) => step.getAttribute("aria-label"))).toEqual([
      "Rank 1: ann, 40",
      "Rank 2: bob, 39",
      "Rank 3: cat, 38",
    ]);
    expect(albums.getByText("dan")).toBeInTheDocument();
    expect(albums.getByText("Total: 1,234")).toBeInTheDocument();
    expect(screen.getAllByText("Nobody yet.")).toHaveLength(3);
  });

  it("says when the ranking cannot be read", async () => {
    admin.getTopMembers.mockRejectedValue(new Error("down"));
    renderPanel();

    expect(await screen.findByText("The top members could not be loaded.")).toBeInTheDocument();
  });
});
