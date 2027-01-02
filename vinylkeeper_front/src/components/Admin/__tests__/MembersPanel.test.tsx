import { describe, it, expect, vi, afterEach, beforeEach } from "vitest";
import { render, screen, cleanup, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import MembersPanel from "@components/Admin/MembersPanel";

const admin = vi.hoisted(() => ({
  getMembers: vi.fn(),
  disableMember: vi.fn(),
  enableMember: vi.fn(),
  deleteMember: vi.fn(),
}));
vi.mock("@services/AdminApiService", () => ({ adminApiService: admin }));

const member = (username: string, overrides = {}) => ({
  username,
  user_uuid: `uuid-${username}`,
  is_active: true,
  is_admin: false,
  collections_count: 3,
  public_collections_count: 1,
  created_at: "2026-12-01T10:00:00Z",
  last_seen_at: null,
  ...overrides,
});

beforeEach(() => {
  const items = [member("banned", { is_active: false }), member("rude"), member("boss", { is_admin: true })];
  admin.getMembers.mockResolvedValue({ items, total: 3, page: 1, limit: 10, total_pages: 1 });
  for (const call of [admin.disableMember, admin.enableMember, admin.deleteMember]) call.mockResolvedValue(undefined);
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

const renderPanel = async () => {
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MembersPanel />
    </QueryClientProvider>
  );
  await screen.findByText("rude");
};

describe("MembersPanel", () => {
  it("lists the accounts, without any action on an admin", async () => {
    await renderPanel();

    const rude = screen.getByText("rude").closest("tr") as HTMLElement;
    expect(within(rude).getByText("3 (1)")).toBeInTheDocument();
    expect(within(rude).getByText("Never")).toBeInTheDocument();
    const boss = screen.getByText("boss").closest("tr") as HTMLElement;
    expect(within(boss).queryByRole("button")).not.toBeInTheDocument();
  });

  it("disables an account once confirmed, and enables one at once", async () => {
    await renderPanel();

    await userEvent.click(screen.getByRole("button", { name: "Disable rude" }));
    expect(admin.disableMember).not.toHaveBeenCalled();
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Disable" }));
    await waitFor(() => expect(admin.disableMember).toHaveBeenCalledWith("uuid-rude"));
    expect(await screen.findByText("The account of rude is disabled.")).toBeInTheDocument();

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await userEvent.click(screen.getByRole("button", { name: "Enable banned" }));
    await waitFor(() => expect(admin.enableMember).toHaveBeenCalledWith("uuid-banned"));
  });

  it("deletes an account only once DELETE is typed", async () => {
    await renderPanel();

    await userEvent.click(screen.getByRole("button", { name: "Delete rude" }));
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getByRole("button", { name: "Delete" })).toBeDisabled();
    await userEvent.type(dialog.getByRole("textbox"), "DELETE");
    await userEvent.click(dialog.getByRole("button", { name: "Delete" }));

    await waitFor(() => expect(admin.deleteMember).toHaveBeenCalledWith("uuid-rude"));
  });

  it("searches once the typing stops, from the first page", async () => {
    await renderPanel();

    await userEvent.type(screen.getByLabelText("Search by username"), "ru");

    await waitFor(() => expect(admin.getMembers).toHaveBeenLastCalledWith("ru", 1, 10));
    expect(admin.getMembers).toHaveBeenCalledTimes(2);
  });
});
