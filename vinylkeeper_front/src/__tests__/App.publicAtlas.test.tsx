import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, useLocation } from "react-router-dom";
import App from "../App";

// A visitor: no session
vi.mock("@contexts/UserContext", () => ({
  useUserContext: () => ({ isUserLoggedIn: false }),
}));
vi.mock("@pages/Atlas/Atlas", () => ({
  default: function AtlasMock({ isPublic }: { isPublic?: boolean }) {
    const location = useLocation();
    return <div data-testid="atlas-page">{`${location.pathname} public=${String(isPublic)}`}</div>;
  },
}));
vi.mock("@pages/Landpage/Landpage", () => ({ default: () => <div data-testid="landpage" /> }));
vi.mock("@pages/Collections/PublicCollection", () => ({ default: () => <div data-testid="shared-collection" /> }));

afterEach(cleanup);

const renderAt = (url: string) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
    <MemoryRouter initialEntries={[url]}>
      <App />
    </MemoryRouter>
    </QueryClientProvider>
  );

// The pages of App load lazily: the first one can take seconds when the whole suite runs at once
const LOAD = { timeout: 8000 };

describe("Public Atlas", { timeout: 15000 }, () => {
  it("is open to visitors, read only, with Log in and Sign up links to the home page", async () => {
    renderAt("/atlas");

    expect(await screen.findByTestId("atlas-page", {}, LOAD)).toHaveTextContent("/atlas public=true");
    expect(screen.getByRole("link", { name: "Log in" })).toHaveAttribute("href", "/?auth=login");
    expect(screen.getByRole("link", { name: "Sign up" })).toHaveAttribute("href", "/?auth=register");
    // The footer of the home page, with its terms and its presentation
    expect(screen.getByText(/Terms and conditions/)).toBeInTheDocument();
    expect(screen.getByText(/by Quentin Genet/)).toBeInTheDocument();
  });

  it("is reached from the former /places URL", async () => {
    renderAt("/places");
    expect(await screen.findByTestId("atlas-page", {}, LOAD)).toHaveTextContent("/atlas public=true");
  });

  it("opens the link of a shared collection, never a collection by its id", async () => {
    renderAt("/shared/0123456789abcdef0123456789abcdef");
    expect(await screen.findByTestId("shared-collection", {}, LOAD)).toBeInTheDocument();
    cleanup();

    renderAt("/collections/12");
    expect(await screen.findByTestId("landpage", {}, LOAD)).toBeInTheDocument();
  });

  it("leaves every other page of the app closed to visitors", async () => {
    renderAt("/dashboard");
    expect(await screen.findByTestId("landpage", {}, LOAD)).toBeInTheDocument();
    expect(screen.queryByTestId("atlas-page")).not.toBeInTheDocument();
  });
});
