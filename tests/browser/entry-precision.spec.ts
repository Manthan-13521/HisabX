import { expect, test } from "@playwright/test";

test("large fractional sale shows the Rust-equivalent total before saving", async ({ page }) => {
  await page.addInitScript(() => {
    const fakeToken = "browser-test-session";
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: {
        invoke: async (command: string, input: { token?: string }) => {
          switch (command) {
            case "cmd_auth_status":
              return {
                authenticated: input.token === fakeToken,
                mustChangePassword: false,
                dbIntegrityOk: true,
                startupWarnings: [],
              };
            case "cmd_login":
              return { token: fakeToken, username: "business", mustChangePassword: false };
            case "cmd_get_business_profile":
              return { name: "Synthetic QA", theme: "light", gstNumber: "", paymentMethods: ["cash"] };
            case "cmd_list_sales_register":
              return {
                data: [], total: 0, page: 1, limit: 30,
                sentCount: 0, receivedCount: 0, sentTotalPaise: 0, receivedTotalPaise: 0,
              };
            case "cmd_get_shortcuts":
            case "cmd_list_product_catalog":
              return [];
            default:
              throw new Error(`Unexpected mock IPC command ${command}`);
          }
        },
      },
    });
  });

  await page.goto("/#/sales");
  await page.getByLabel("Password / PIN").fill("browser-test-value");
  await page.getByRole("button", { name: "Unlock Hisab Vault" }).click();
  await page.getByRole("button", { name: "New Entry", exact: true }).click();
  await page.getByLabel("Qty row 1").fill("90625.001");
  await page.getByLabel("Unit Price row 1").fill("1000004.99");
  // 90,625.001 × 1,000,004.99 rounds to 9,062,545,321,875 paise.
  await expect(page.getByText("Total Amount", { exact: true }).locator(".."))
    .toHaveText(/Total Amount\s*₹90,62,54,53,218\.75/);
});
