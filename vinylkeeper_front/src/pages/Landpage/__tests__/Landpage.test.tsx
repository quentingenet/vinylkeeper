import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import Landpage from "@pages/Landpage/Landpage";

vi.mock("@contexts/UserContext", () => ({
  useUserContext: () => ({
    isLoading: false,
    setIsLoading: vi.fn(),
    setIsUserLoggedIn: vi.fn(),
    setCurrentUser: vi.fn(),
  }),
}));
vi.mock("@components/Landpage/Background", () => ({ default: () => null }));

afterEach(cleanup);

const renderLandpage = (url = "/", state?: unknown) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
    <MemoryRouter initialEntries={[{ pathname: "/", search: url.slice(1), state }]}>
      <Landpage />
    </MemoryRouter>
    </QueryClientProvider>
  );

describe("Landpage", () => {
  it("shows a single Enter button instead of separate Login and Sign up buttons", () => {
    renderLandpage();

    expect(screen.getByRole("button", { name: "Enter" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Login" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sign up" })).not.toBeInTheDocument();
  });

  it("opens the login form from Enter, then switches to sign up and back", async () => {
    const user = userEvent.setup();
    renderLandpage();

    await user.click(screen.getByRole("button", { name: "Enter" }));
    expect(screen.getByRole("button", { name: "Login" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Sign up" }));
    expect(screen.getByRole("button", { name: "Join now" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Login" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Log in" }));
    expect(screen.getByRole("button", { name: "Login" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Join now" })).not.toBeInTheDocument();
  });

  it("keeps the landing light: the tour of the app lives in the Atlas join popup", () => {
    renderLandpage();

    expect(screen.queryByRole("button", { name: /Take a look inside/ })).not.toBeInTheDocument();
    expect(screen.getByText("or")).toBeInTheDocument();
  });

  it("opens the sign up form from the link of the public Atlas", () => {
    renderLandpage("/?auth=register");
    expect(screen.getByRole("button", { name: "Join now" })).toBeInTheDocument();
  });

  it("opens the login form from the link of the public Atlas", () => {
    renderLandpage("/?auth=login");
    expect(screen.getByRole("button", { name: "Login" })).toBeInTheDocument();
  });

  it("confirms the new password after a reset, with the login form open", () => {
    renderLandpage("/?auth=login", { passwordReset: true });
    expect(screen.getByText("Your password has been changed. Log in with your new password.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Login" })).toBeInTheDocument();
  });

  it("says nothing about a password without a reset", () => {
    renderLandpage("/?auth=login");
    expect(screen.queryByText(/Your password has been changed/)).not.toBeInTheDocument();
  });

  it("offers to just explore the Vinyl Atlas", () => {
    renderLandpage();
    expect(screen.getByRole("link", { name: "just explore the Vinyl Atlas" })).toHaveAttribute("href", "/atlas");
  });
});
