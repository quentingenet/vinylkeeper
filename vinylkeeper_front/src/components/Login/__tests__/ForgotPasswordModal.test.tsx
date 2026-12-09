import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, cleanup } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ForgotPasswordModal from "@components/Login/ForgotPasswordModal";

const api = vi.hoisted(() => ({ forgotPassword: vi.fn() }));

vi.mock("@hooks/useDetectMobile", () => ({ default: () => ({ isMobile: false }) }));
vi.mock("@services/UserApiService", () => ({ userApiService: api }));

afterEach(() => {
  cleanup();
  sessionStorage.clear();
  vi.clearAllMocks();
});

describe("ForgotPasswordModal", () => {
  it("says what it is for before asking for the email", () => {
    render(<ForgotPasswordModal openForgotPassword setOpenForgotPassword={vi.fn()} setForgotPassword={vi.fn()} />);

    expect(screen.getByRole("presentation", { name: "Forgot your password?" })).toBeInTheDocument();
    expect(screen.getByText(/we send you a link to choose a new password/)).toBeInTheDocument();
    expect(screen.getByLabelText("Email")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Send Reset Link" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeEnabled();
  });
});

describe("ForgotPasswordModal answer", () => {
  it("never claims a mail was sent: the account may not exist", async () => {
    api.forgotPassword.mockResolvedValue({ message: "ok" });
    const user = userEvent.setup();
    render(<ForgotPasswordModal openForgotPassword setOpenForgotPassword={vi.fn()} setForgotPassword={vi.fn()} />);

    await user.type(screen.getByLabelText("Email"), "someone@example.com");
    await user.click(screen.getByRole("button", { name: "Send Reset Link" }));

    expect(await screen.findByText(/If an account exists with this email/)).toBeInTheDocument();
    expect(screen.queryByText(/Mail sent/)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryByText(/If an account exists with this email/)).not.toBeInTheDocument();
  });
});

describe("ForgotPasswordModal sending", () => {
  const renderModal = () =>
    render(<ForgotPasswordModal openForgotPassword setOpenForgotPassword={vi.fn()} setForgotPassword={vi.fn()} />);

  it("sends a single request for a quick double click, then keeps the button disabled", async () => {
    api.forgotPassword.mockResolvedValue({ message: "ok" });
    const user = userEvent.setup();
    renderModal();

    await user.type(screen.getByLabelText("Email"), "someone@example.com");
    await user.dblClick(screen.getByRole("button", { name: "Send Reset Link" }));

    expect(await screen.findByText(/If an account exists with this email/)).toBeInTheDocument();
    expect(api.forgotPassword).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("button", { name: "Send Reset Link" })).toBeDisabled();
  });

  it("stays disabled when the popup opens again within the minute", async () => {
    api.forgotPassword.mockResolvedValue({ message: "ok" });
    const user = userEvent.setup();
    renderModal();
    await user.type(screen.getByLabelText("Email"), "someone@example.com");
    await user.click(screen.getByRole("button", { name: "Send Reset Link" }));
    await screen.findByText(/If an account exists with this email/);
    cleanup();

    renderModal();
    await user.type(screen.getByLabelText("Email"), "someone@example.com");
    expect(screen.getByRole("button", { name: "Send Reset Link" })).toBeDisabled();
  });

  it("is enabled again once the minute is over", async () => {
    sessionStorage.setItem("vk_forgot_password_until", String(Date.now() - 1));
    const user = userEvent.setup();
    renderModal();
    await user.type(screen.getByLabelText("Email"), "someone@example.com");
    expect(screen.getByRole("button", { name: "Send Reset Link" })).toBeEnabled();
  });
});
