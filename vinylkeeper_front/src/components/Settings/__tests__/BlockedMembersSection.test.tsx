import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import BlockedMembersSection from "@components/Settings/BlockedMembersSection";

const api = vi.hoisted(() => ({ getBlockedMembers: vi.fn(), unblockMember: vi.fn() }));
vi.mock("@services/UserApiService", () => ({ userApiService: api }));
vi.mock("@contexts/UserContext", () => ({ useUserContext: () => ({ currentUser: { user_uuid: "me-1" } }) }));

const BOB = { username: "bob", user_uuid: "b-1", blocked_at: "2026-12-30T10:00:00Z" };

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const renderSection = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <BlockedMembersSection />
    </QueryClientProvider>
  );

describe("BlockedMembersSection", () => {
  it("says when nobody is blocked", async () => {
    api.getBlockedMembers.mockResolvedValue([]);
    renderSection();

    expect(await screen.findByText("You haven't blocked anyone.")).toBeInTheDocument();
  });

  it("unblocks a member once confirmed", async () => {
    api.getBlockedMembers.mockResolvedValueOnce([BOB]).mockResolvedValue([]);
    api.unblockMember.mockResolvedValue(undefined);
    renderSection();

    const list = await screen.findByRole("list", { name: "Blocked members" });
    await userEvent.click(within(list).getByRole("button", { name: "Unblock" }));
    const dialog = await screen.findByRole("dialog", { name: "Unblock bob?" });
    expect(within(dialog).getByText(/will see each other's public collections/)).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Unblock" }));

    expect(api.unblockMember).toHaveBeenCalledWith("b-1");
    expect(await screen.findByText("You haven't blocked anyone.")).toBeInTheDocument();
  });

  it("cancelling keeps the block", async () => {
    api.getBlockedMembers.mockResolvedValue([BOB]);
    renderSection();

    await userEvent.click(await screen.findByRole("button", { name: "Unblock" }));
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.unblockMember).not.toHaveBeenCalled();
    expect(screen.getByText("bob")).toBeInTheDocument();
  });
});
