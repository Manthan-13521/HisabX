import { expect, test } from "@playwright/test";

test("linking an untaxed sale keeps its total until GST is explicitly chosen", async ({ page }) => {
  await page.addInitScript(() => {
    const sale = {
      id: "sale-5000", revision: 1, txDate: "2026-12-26", customerId: "party",
      customerName: "Synthetic Party", amountPaise: 500000, subtotalPaise: 500000,
      cgstPaise: 0, sgstPaise: 0, igstPaise: 0, discountPaise: 0, transportationCostPaise: 0,
      notes: "", items: [{ name: "Fan", unit: "Pcs", qtyMilli: 1000, pricePaise: 500000 }],
    };
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      value: {
        invoke: async (command: string, args: { token?: string }) => {
          switch (command) {
            case "cmd_auth_status":
              return { authenticated: args.token === "test", mustChangePassword: false, dbIntegrityOk: true, startupWarnings: [] };
            case "cmd_login": return { token: "test", username: "business", mustChangePassword: false };
            case "cmd_get_business_profile": return { name: "QA", theme: "light", gstNumber: "", paymentMethods: ["cash"] };
            case "cmd_list_sales_register": return { data: [sale], total: 1, totalPages: 1 };
            case "cmd_get_next_invoice_number": return "QA-01";
            case "cmd_list_invoices_paginated": return { data: [], total: 0, totalPages: 1 };
            case "cmd_invoice_sale": return sale;
            case "cmd_get_customer_detail":
              return { customer: { id: "party", name: sale.customerName, businessName: "", address: "", phone: "", gstNumber: "" } };
            case "cmd_get_shortcuts":
            case "cmd_list_product_catalog": return [];
            default: throw new Error("Unexpected IPC command " + command);
          }
        },
      },
    });
  });
  await page.goto("/#/invoice");
  await page.getByLabel("Password / PIN").fill("browser-test-value");
  await page.getByRole("button", { name: "Unlock Hisab Vault" }).click();
  await page.getByLabel("Link existing sale transaction").selectOption("sale-5000");
  await expect(page.getByText(/Grand Total:/)).toContainText("₹5,000.00");
  const toast = page.getByText("Loaded sale transaction details for linked invoice");
  await expect(toast).toBeVisible();
  await page.emulateMedia({ media: "print" });
  await expect(toast).toBeHidden();
  for (const width of [690, 960]) {
    await page.setViewportSize({ width, height: 900 });
    const invoice = page.locator("#a4-invoice");
    await expect(invoice).toBeVisible();
    const right = await invoice.evaluate(el => Math.max(...Array.from(
      el.querySelectorAll("div, th, td"), node => node.getBoundingClientRect().right
    )));
    expect(right).toBeLessThanOrEqual(width);
  }
  await page.emulateMedia({ media: "screen" });
  await page.getByRole("button", { name: "GST Tax Invoice" }).click();
  await expect(page.getByText(/Grand Total:/)).toContainText("₹5,900.00");
  await expect(page.getByText(/differs from the recorded sale/)).toBeVisible();
  await page.getByRole("button", { name: "Non-GST Bill" }).click();
  await expect(page.getByText(/differs from the recorded sale/)).toHaveCount(0);
  await expect(page.getByText(/Grand Total:/)).toContainText("₹5,000.00");
});
