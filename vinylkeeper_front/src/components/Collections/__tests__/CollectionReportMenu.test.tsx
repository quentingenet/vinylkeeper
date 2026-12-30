import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import CollectionReportMenu from "@components/Collections/CollectionReportMenu";
import { COMMUNITY_COLLECTIONS_URL } from "@utils/GlobalUrls";

const api = vi.hoisted(() => ({ reportCollection: vi.fn() }));
vi.mock("@services/CollectionApiService", () => ({
  collectionApiService: api,
  COLLECTION_REPORT_REASONS: ["offensive", "spam", "other"],
}));
const users = vi.hoisted(() => ({ blockMember: vi.fn() }));
vi.mock("@services/UserApiService", () => ({ userApiService: users }));
vi.mock("@contexts/UserContext", () => ({ useUserContext: () => ({ currentUser: { user_uuid: "me-1" } }) }));

const OWNER_UUID = "a0000000-0000-4000-8000-000000000001";

/** Where the menu sent the user, with the state it gave */
function Landing() {
  const location = useLocation();
  return <p data-testid="landing">{`${location.pathname}${location.search} ${JSON.stringify(location.state)}`}</p>;
}

const renderMenu = (backTo?: string) =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { mutations: { retry: false } } })}>
      <MemoryRouter initialEntries={[{ pathname: "/collections/4", state: backTo ? { backTo } : null }]}>
        <Routes>
          <Route
            path="/collections/4"
            element={
              <CollectionReportMenu
                collectionId={4}
                collectionName="Bob's crates"
                ownerUuid={OWNER_UUID}
                ownerUsername="bob"
              />
            }
          />
          <Route path="/collections" element={<Landing />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>
  );

async function openBlock() {
  await userEvent.click(screen.getByRole("button", { name: "More actions" }));
  await userEvent.click(screen.getByRole("menuitem", { name: "Block this user" }));
  return screen.findByRole("dialog", { name: "Block bob?" });
}

async function openReport() {
  await userEvent.click(screen.getByRole("button", { name: "More actions" }));
  await userEvent.click(screen.getByRole("menuitem", { name: "Report abuse" }));
  return screen.findByRole("dialog", { name: "Report this collection" });
}

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("CollectionReportMenu", () => {
  it("hides the report behind a discreet menu", () => {
    renderMenu();

    expect(screen.getByRole("button", { name: "More actions" })).toBeInTheDocument();
    expect(screen.queryByText("Report abuse")).not.toBeInTheDocument();
  });

  it("asks why, then sends the report once confirmed", async () => {
    api.reportCollection.mockResolvedValue({ message: "ok" });
    renderMenu();

    await openReport();
    expect(screen.getByText(/Why do you report Bob's crates\?/)).toBeInTheDocument();
    const send = screen.getByRole("button", { name: "Report" });
    expect(send).toBeDisabled();

    await userEvent.click(screen.getByRole("radio", { name: "Spam or advertising" }));
    await userEvent.type(screen.getByLabelText("Tell us more (optional)"), "Ads in every record");
    await userEvent.click(send);

    expect(await screen.findByText("Thanks, an admin will check this collection.")).toBeInTheDocument();
    expect(api.reportCollection).toHaveBeenCalledWith(4, "spam", "Ads in every record");
  });

  it("cancelling sends nothing", async () => {
    renderMenu();

    await openReport();
    await userEvent.click(screen.getByRole("radio", { name: "Something else" }));
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.reportCollection).not.toHaveBeenCalled();
  });

  it("tells why the server refused it", async () => {
    api.reportCollection.mockRejectedValue({ code: 4009, message: "You already reported this collection: an admin will check it.", details: {} });
    renderMenu();

    await openReport();
    await userEvent.click(screen.getByRole("radio", { name: "Offensive or inappropriate content" }));
    await userEvent.click(screen.getByRole("button", { name: "Report" }));

    expect(await screen.findByText("You already reported this collection: an admin will check it.")).toBeInTheDocument();
  });

  it("explains a block, then blocks the owner and goes back to the community list", async () => {
    users.blockMember.mockResolvedValue(undefined);
    renderMenu(`${COMMUNITY_COLLECTIONS_URL}&page=2`);

    await openBlock();
    expect(screen.getByText(/no longer see each other's public collections/)).toBeInTheDocument();
    expect(screen.getByText("bob is not told. Admins can see blocks to keep the community safe.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Block" }));

    expect(users.blockMember).toHaveBeenCalledWith(OWNER_UUID);
    expect(await screen.findByTestId("landing")).toHaveTextContent(
      `${COMMUNITY_COLLECTIONS_URL}&page=2 {"blockedOwnerUuid":"${OWNER_UUID}"}`
    );
  });

  it("cancelling a block blocks nobody", async () => {
    renderMenu();

    await openBlock();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(users.blockMember).not.toHaveBeenCalled();
  });

  it("keeps the dialog open when the block fails", async () => {
    users.blockMember.mockRejectedValue(new Error("down"));
    renderMenu();

    await openBlock();
    await userEvent.click(screen.getByRole("button", { name: "Block" }));

    expect(await screen.findByText("The member could not be blocked. Please try again later.")).toBeInTheDocument();
    expect(screen.queryByTestId("landing")).not.toBeInTheDocument();
  });
});
